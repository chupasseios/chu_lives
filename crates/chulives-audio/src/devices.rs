//! WASAPI audio device enumeration, active WASAPI audio session discovery,
//! Windows process-tree root resolution (solving multi-process apps like Discord,
//! Chrome, Electron, and game launchers without duplicating capture), and
//! `IMMNotificationClient` hot-plug watching.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub is_capture: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioAppInfo {
    /// Lowercase normalized executable name (e.g. `discord.exe`).
    pub exe_key: String,
    /// Human-readable display label (e.g. `Discord` or `chrome.exe`).
    pub display_name: String,
    /// Deduplicated root PIDs covering all processes of this application.
    pub root_pids: Vec<u32>,
    /// All active PIDs belonging to this application.
    pub all_pids: Vec<u32>,
    /// Whether Windows reports an active WASAPI audio session for this app right now.
    pub has_audio_session: bool,
}

#[derive(Debug, Clone)]
pub enum DeviceEvent {
    Added(String),
    Removed(String),
    StateChanged { id: String, state: u32 },
    DefaultChanged { is_capture: bool, id: String },
}

/// Snapshot of Windows process parent-child relationships and executable image names.
/// Used to resolve multi-process apps (Chrome, Electron, Discord, games with launchers)
/// into deduplicated process-tree roots so audio is never missed AND never captured twice.
#[derive(Debug, Clone, Default)]
pub struct ProcessTree {
    pub parent_of: HashMap<u32, u32>,
    pub exe_of: HashMap<u32, String>,
}

impl ProcessTree {
    /// Constructs a `ProcessTree` from raw entries (also used by unit tests).
    pub fn from_entries(entries: impl IntoIterator<Item = (u32, u32, String)>) -> Self {
        let mut parent_of = HashMap::new();
        let mut exe_of = HashMap::new();
        for (pid, ppid, exe) in entries {
            parent_of.insert(pid, ppid);
            exe_of.insert(pid, exe.to_ascii_lowercase());
        }
        Self { parent_of, exe_of }
    }

    #[cfg(windows)]
    pub fn capture_snapshot() -> Self {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        };

        let mut parent_of = HashMap::new();
        let mut exe_of = HashMap::new();

        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return Self::default();
            };
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut entry).is_ok() {
                loop {
                    let end = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let exe =
                        String::from_utf16_lossy(&entry.szExeFile[..end]).to_ascii_lowercase();
                    parent_of.insert(entry.th32ProcessID, entry.th32ParentProcessID);
                    exe_of.insert(entry.th32ProcessID, exe);

                    if Process32NextW(snap, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }

        Self { parent_of, exe_of }
    }

    #[cfg(not(windows))]
    pub fn capture_snapshot() -> Self {
        Self::default()
    }

    /// Walks up the process tree to find the highest ancestor sharing the same executable name.
    /// This stops before unrelated parent shells like `explorer.exe` or `svchost.exe`.
    pub fn same_exe_root(&self, pid: u32) -> u32 {
        let Some(target_exe) = self.exe_of.get(&pid) else {
            return pid;
        };
        let mut current = pid;
        let mut visited = HashSet::new();
        visited.insert(current);
        while let Some(&parent) = self.parent_of.get(&current) {
            if parent == 0 || !visited.insert(parent) {
                break;
            }
            if self.exe_of.get(&parent) == Some(target_exe) {
                current = parent;
            } else {
                break;
            }
        }
        current
    }

    /// Returns true if `ancestor` is an ancestor of `pid` (strictly above it in the tree).
    pub fn is_ancestor(&self, ancestor: u32, pid: u32) -> bool {
        if ancestor == pid {
            return false;
        }
        let mut current = pid;
        let mut visited = HashSet::new();
        visited.insert(current);
        while let Some(&parent) = self.parent_of.get(&current) {
            if parent == 0 || !visited.insert(parent) {
                return false;
            }
            if parent == ancestor {
                return true;
            }
            current = parent;
        }
        false
    }

    /// Removes any PID that is already a descendant of another PID in the set,
    /// guaranteeing zero duplicate capture when opening multiple `INCLUDE_TARGET_PROCESS_TREE` streams.
    pub fn deduplicate_roots(&self, candidates: &[u32]) -> Vec<u32> {
        let unique: BTreeSet<u32> = candidates.iter().copied().filter(|&p| p != 0).collect();
        unique
            .iter()
            .copied()
            .filter(|&pid| !unique.iter().any(|&other| self.is_ancestor(other, pid)))
            .collect()
    }

    /// Resolves ALL disjoint process-tree roots for an executable name (e.g. `discord.exe`),
    /// covering multi-process apps whose audio renderer may be a sibling or child of the UI window.
    pub fn roots_for_exe(&self, exe_key: &str) -> Vec<u32> {
        let needle = exe_key.to_ascii_lowercase();
        let matching: Vec<u32> = self
            .exe_of
            .iter()
            .filter(|(_, name)| name.as_str() == needle)
            .map(|(&pid, _)| self.same_exe_root(pid))
            .collect();
        self.deduplicate_roots(&matching)
    }

    /// Given a captured window's PID, resolves the app's executable name and all disjoint roots
    /// so Mode A captures audio even when a child or sibling process produces the audio.
    pub fn roots_for_window_pid(&self, window_pid: u32) -> (Option<String>, Vec<u32>) {
        if let Some(exe) = self.exe_of.get(&window_pid).cloned() {
            let mut roots = self.roots_for_exe(&exe);
            if roots.is_empty() {
                roots.push(window_pid);
            }
            (Some(exe), roots)
        } else {
            (None, vec![window_pid])
        }
    }

    /// Given active audio-session PIDs and a set of excluded exe names (plus CHULIVES' own PID),
    /// computes the deduplicated set of non-excluded process roots for Mode B multi-exclusion mixing.
    pub fn non_excluded_roots(
        &self,
        active_session_pids: &[u32],
        excluded_exes: &[String],
        self_pid: u32,
    ) -> Vec<u32> {
        let excluded: HashSet<String> = excluded_exes
            .iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        let self_root = self.same_exe_root(self_pid);
        let mut candidates = Vec::new();

        for &pid in active_session_pids {
            if pid == 0 || pid == self_pid || self.is_ancestor(self_root, pid) {
                continue;
            }
            let exe = self.exe_of.get(&pid).map(String::as_str).unwrap_or("");
            if excluded.contains(exe) {
                continue;
            }
            let root = self.same_exe_root(pid);
            let root_exe = self.exe_of.get(&root).map(String::as_str).unwrap_or("");
            if excluded.contains(root_exe) || root == self_root {
                continue;
            }
            candidates.push(root);
        }

        self.deduplicate_roots(&candidates)
    }
}

#[cfg(windows)]
mod win_enum {
    use super::*;
    use crossbeam_channel::Sender;
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Media::Audio::{
        eCapture, eConsole, eRender, EDataFlow, ERole, IAudioSessionControl2,
        IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, IMMNotificationClient,
        IMMNotificationClient_Impl, MMDeviceEnumerator, DEVICE_STATE, DEVICE_STATE_ACTIVE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED, STGM_READ,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
    use windows_core::{implement, Interface, PCWSTR};

    fn with_com<T>(f: impl FnOnce() -> T) -> T {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let res = f();
        if hr.is_ok() {
            unsafe { CoUninitialize() };
        }
        res
    }

    pub fn enumerate_endpoints(is_capture: bool) -> Vec<AudioDeviceInfo> {
        with_com(|| {
            let mut out = Vec::new();
            let flow = if is_capture { eCapture } else { eRender };
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                (unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) })
            else {
                return out;
            };

            let default_id = unsafe { enumerator.GetDefaultAudioEndpoint(flow, eConsole) }
                .ok()
                .and_then(|d| device_id(&d));

            let Ok(collection) =
                (unsafe { enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) })
            else {
                return out;
            };

            let count = unsafe { collection.GetCount() }.unwrap_or(0);
            for i in 0..count {
                let Ok(dev) = (unsafe { collection.Item(i) }) else {
                    continue;
                };
                let Some(id) = device_id(&dev) else {
                    continue;
                };
                let name = device_friendly_name(&dev).unwrap_or_else(|| id.clone());
                let is_default = default_id.as_deref() == Some(id.as_str());
                out.push(AudioDeviceInfo {
                    id,
                    name,
                    is_default,
                    is_capture,
                });
            }
            out.sort_by_key(|d| (!d.is_default, d.name.to_lowercase()));
            out
        })
    }

    fn device_id(device: &IMMDevice) -> Option<String> {
        unsafe {
            let pwstr = device.GetId().ok()?;
            let s = pwstr.to_string().ok();
            CoTaskMemFree(Some(pwstr.0 as *const _));
            s
        }
    }

    fn device_friendly_name(device: &IMMDevice) -> Option<String> {
        unsafe {
            let store = device.OpenPropertyStore(STGM_READ).ok()?;
            let key = PROPERTYKEY {
                fmtid: PKEY_Device_FriendlyName.fmtid,
                pid: PKEY_Device_FriendlyName.pid,
            };
            let val = store.GetValue(&key).ok()?;
            let text = val.to_string();
            if text.is_empty() {
                None
            } else {
                Some(text)
            }
        }
    }

    /// Queries all PIDs that currently hold a WASAPI audio session on the selected
    /// render device (or across all active render devices when `output_device_id` is None).
    pub fn active_audio_session_pids(output_device_id: Option<&str>) -> Vec<u32> {
        with_com(|| {
            let mut pids = BTreeSet::new();
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                (unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) })
            else {
                return Vec::new();
            };

            let mut devices = Vec::new();
            if let Some(id) = output_device_id {
                let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
                if let Ok(dev) = unsafe { enumerator.GetDevice(PCWSTR(wide.as_ptr())) } {
                    devices.push(dev);
                }
            } else if let Ok(collection) =
                unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
            {
                let count = unsafe { collection.GetCount() }.unwrap_or(0);
                for i in 0..count {
                    if let Ok(dev) = unsafe { collection.Item(i) } {
                        devices.push(dev);
                    }
                }
            }

            for dev in devices {
                let Ok(mgr): Result<IAudioSessionManager2, _> =
                    (unsafe { dev.Activate(CLSCTX_ALL, None) })
                else {
                    continue;
                };
                let Ok(session_enum) = (unsafe { mgr.GetSessionEnumerator() }) else {
                    continue;
                };
                let count = unsafe { session_enum.GetCount() }.unwrap_or(0);
                for i in 0..count {
                    let Ok(ctrl) = (unsafe { session_enum.GetSession(i) }) else {
                        continue;
                    };
                    if let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() {
                        if let Ok(pid) = unsafe { ctrl2.GetProcessId() } {
                            if pid != 0 {
                                pids.insert(pid);
                            }
                        }
                    }
                }
            }

            pids.into_iter().collect()
        })
    }

    #[implement(IMMNotificationClient)]
    struct NotificationSink {
        tx: Sender<DeviceEvent>,
    }

    impl IMMNotificationClient_Impl for NotificationSink_Impl {
        fn OnDeviceStateChanged(
            &self,
            pwstrdeviceid: &PCWSTR,
            dwnewstate: DEVICE_STATE,
        ) -> windows_core::Result<()> {
            if let Ok(id) = unsafe { pwstrdeviceid.to_string() } {
                let _ = self.tx.try_send(DeviceEvent::StateChanged {
                    id,
                    state: dwnewstate.0,
                });
            }
            Ok(())
        }

        fn OnDeviceAdded(&self, pwstrdeviceid: &PCWSTR) -> windows_core::Result<()> {
            if let Ok(id) = unsafe { pwstrdeviceid.to_string() } {
                let _ = self.tx.try_send(DeviceEvent::Added(id));
            }
            Ok(())
        }

        fn OnDeviceRemoved(&self, pwstrdeviceid: &PCWSTR) -> windows_core::Result<()> {
            if let Ok(id) = unsafe { pwstrdeviceid.to_string() } {
                let _ = self.tx.try_send(DeviceEvent::Removed(id));
            }
            Ok(())
        }

        fn OnDefaultDeviceChanged(
            &self,
            flow: EDataFlow,
            _role: ERole,
            pwstrdefaultdeviceid: &PCWSTR,
        ) -> windows_core::Result<()> {
            if let Ok(id) = unsafe { pwstrdefaultdeviceid.to_string() } {
                let _ = self.tx.try_send(DeviceEvent::DefaultChanged {
                    is_capture: flow == eCapture,
                    id,
                });
            }
            Ok(())
        }

        fn OnPropertyValueChanged(
            &self,
            _pwstrdeviceid: &PCWSTR,
            _key: &PROPERTYKEY,
        ) -> windows_core::Result<()> {
            Ok(())
        }
    }

    pub struct DeviceNotificationWatcher {
        enumerator: IMMDeviceEnumerator,
        client: IMMNotificationClient,
    }

    // SAFETY: COM proxy registered via MTA enumerator, unregistered on Drop.
    unsafe impl Send for DeviceNotificationWatcher {}

    impl DeviceNotificationWatcher {
        pub fn start(tx: Sender<DeviceEvent>) -> Option<Self> {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
                let client: IMMNotificationClient = NotificationSink { tx }.into();
                enumerator
                    .RegisterEndpointNotificationCallback(&client)
                    .ok()?;
                Some(Self { enumerator, client })
            }
        }
    }

    impl Drop for DeviceNotificationWatcher {
        fn drop(&mut self) {
            unsafe {
                let _ = self
                    .enumerator
                    .UnregisterEndpointNotificationCallback(&self.client);
            }
        }
    }
}

#[cfg(windows)]
pub use win_enum::DeviceNotificationWatcher;

#[cfg(not(windows))]
pub struct DeviceNotificationWatcher;

#[cfg(not(windows))]
impl DeviceNotificationWatcher {
    pub fn start(_tx: crossbeam_channel::Sender<DeviceEvent>) -> Option<Self> {
        None
    }
}

pub fn enumerate_render_devices() -> Vec<AudioDeviceInfo> {
    #[cfg(windows)]
    {
        win_enum::enumerate_endpoints(false)
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn enumerate_capture_devices() -> Vec<AudioDeviceInfo> {
    #[cfg(windows)]
    {
        win_enum::enumerate_endpoints(true)
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

pub fn active_audio_session_pids(output_device_id: Option<&str>) -> Vec<u32> {
    #[cfg(windows)]
    {
        win_enum::active_audio_session_pids(output_device_id)
    }
    #[cfg(not(windows))]
    {
        let _ = output_device_id;
        Vec::new()
    }
}

/// Enumerates running applications suitable for Mode A (target) or Mode B (exclusion),
/// combining active WASAPI audio sessions with running desktop processes, grouped by
/// executable name with deduplicated process-tree roots.
pub fn enumerate_audio_apps(output_device_id: Option<&str>) -> Vec<AudioAppInfo> {
    let self_pid = std::process::id();
    let tree = ProcessTree::capture_snapshot();
    let session_pids: HashSet<u32> = active_audio_session_pids(output_device_id)
        .into_iter()
        .collect();

    let mut grouped: BTreeMap<String, (Vec<u32>, bool)> = BTreeMap::new();
    for (&pid, exe) in &tree.exe_of {
        if pid == 0 || pid == self_pid || exe.is_empty() {
            continue;
        }
        // Always include active WASAPI audio sessions + well-known user apps; skip kernel/system noise.
        let is_session = session_pids.contains(&pid);
        let is_system_noise = matches!(
            exe.as_str(),
            "system"
                | "registry"
                | "smss.exe"
                | "csrss.exe"
                | "wininit.exe"
                | "services.exe"
                | "lsass.exe"
                | "svchost.exe"
                | "dwm.exe"
                | "audiodg.exe"
                | "fontdrvhost.exe"
                | "conhost.exe"
                | "runtimebroker.exe"
                | "searchhost.exe"
                | "shellexperiencehost.exe"
                | "startmenuexperiencehost.exe"
                | "taskhostw.exe"
                | "sihost.exe"
                | "ctfmon.exe"
                | "dllhost.exe"
                | "wmiprvse.exe"
        );
        if !is_session && is_system_noise {
            continue;
        }
        let entry = grouped
            .entry(exe.clone())
            .or_insert_with(|| (Vec::new(), false));
        entry.0.push(pid);
        if is_session {
            entry.1 = true;
        }
    }

    let mut apps: Vec<AudioAppInfo> = grouped
        .into_iter()
        .filter(|(exe, (_, has_session))| {
            *has_session
                || matches!(
                    exe.as_str(),
                    "discord.exe"
                        | "discordptb.exe"
                        | "discordcanary.exe"
                        | "spotify.exe"
                        | "chrome.exe"
                        | "msedge.exe"
                        | "firefox.exe"
                        | "opera.exe"
                        | "brave.exe"
                        | "vlc.exe"
                        | "obs64.exe"
                )
        })
        .map(|(exe_key, (all_pids, has_audio_session))| {
            let root_pids = tree.roots_for_exe(&exe_key);
            let display_name = pretty_app_name(&exe_key);
            AudioAppInfo {
                exe_key,
                display_name,
                root_pids,
                all_pids,
                has_audio_session,
            }
        })
        .collect();

    apps.sort_by(|a, b| {
        b.has_audio_session.cmp(&a.has_audio_session).then_with(|| {
            a.display_name
                .to_lowercase()
                .cmp(&b.display_name.to_lowercase())
        })
    });
    apps
}

fn pretty_app_name(exe_key: &str) -> String {
    match exe_key {
        "discord.exe" => "Discord".into(),
        "discordptb.exe" => "Discord PTB".into(),
        "discordcanary.exe" => "Discord Canary".into(),
        "spotify.exe" => "Spotify".into(),
        "chrome.exe" => "Google Chrome".into(),
        "msedge.exe" => "Microsoft Edge".into(),
        "firefox.exe" => "Firefox".into(),
        "brave.exe" => "Brave".into(),
        "opera.exe" => "Opera".into(),
        "vlc.exe" => "VLC Media Player".into(),
        other => {
            let stem = other.strip_suffix(".exe").unwrap_or(other);
            let mut chars = stem.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => other.to_string(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_multi_process_electron_app_to_single_root_without_duplicates() {
        // Explorer(100) -> Discord root(200) -> Discord renderer/window(201) + Discord audio(202)
        // Plus Chrome(300) -> Chrome audio service(301)
        let tree = ProcessTree::from_entries([
            (100, 1, "explorer.exe".into()),
            (200, 100, "discord.exe".into()),
            (201, 200, "discord.exe".into()),
            (202, 200, "discord.exe".into()),
            (300, 100, "chrome.exe".into()),
            (301, 300, "chrome.exe".into()),
            (400, 100, "chulives.exe".into()),
        ]);

        // Window belongs to renderer PID 201, audio comes from sibling PID 202:
        // resolving window PID 201 MUST return root PID 200 (covering both 201 and 202!).
        let (exe, roots) = tree.roots_for_window_pid(201);
        assert_eq!(exe.as_deref(), Some("discord.exe"));
        assert_eq!(roots, vec![200]);

        // Mode B excluding discord.exe while chrome(301), discord(202), and chulives(400) have audio:
        let included = tree.non_excluded_roots(&[202, 301, 400], &["discord.exe".into()], 400);
        assert_eq!(included, vec![300]);
    }

    #[test]
    fn deduplicates_nested_candidates_to_prevent_double_capture() {
        let tree = ProcessTree::from_entries([
            (10, 1, "game_launcher.exe".into()),
            (20, 10, "game.exe".into()),
            (30, 20, "game.exe".into()),
            (40, 1, "game.exe".into()), // separate disjoint instance
        ]);
        let dedup = tree.deduplicate_roots(&[10, 20, 30, 40]);
        assert_eq!(dedup, vec![10, 40]);
    }
}
