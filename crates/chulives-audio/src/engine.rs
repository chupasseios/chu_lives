//! High-level audio orchestrator managing Mode A (single-app tree capture),
//! Mode B (system audio with 0, 1, or N non-muted app exclusions), Mode C
//! (independent microphone + output device selection + hot-plug recovery),
//! and dynamic process-tree reconciliation on a non-realtime supervisor thread.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chulives_core::config::{AudioCaptureMode, AudioSettings};
use chulives_core::metrics::AudioMeters;
use crossbeam_channel::{Receiver, Sender};
use parking_lot::RwLock;

use crate::devices::{
    active_audio_session_pids, DeviceEvent, DeviceNotificationWatcher, ProcessTree,
};
use crate::mixer::{BusRole, MixerControl, MixerInput, MixerParams, RealtimeMixer};
use crate::wasapi::{WasapiCaptureKind, WasapiCaptureStream};
use crate::{AudioError, EncodedAudioPacket, OPUS_FRAME_FLOATS};

/// Ring buffer capacity per WASAPI source: 160 ms stereo @ 48 kHz (15,360 floats).
const SOURCE_RING_CAPACITY: usize = OPUS_FRAME_FLOATS * 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioRoutingStrategy {
    Disabled,
    /// Mode A: capturing target app's disjoint process roots via `INCLUDE_TARGET_PROCESS_TREE`.
    ModeASingleApp {
        app_label: String,
        pids: Vec<u32>,
    },
    /// Mode B (0 exclusions): standard WASAPI loopback on the selected render endpoint.
    ModeBEndpointLoopback,
    /// Mode B (1 excluded app with 1 process tree): native `EXCLUDE_TARGET_PROCESS_TREE`.
    ModeBNativeExclude {
        excluded_app: String,
        excluded_pid: u32,
    },
    /// Mode B (>=2 excluded apps or multi-root exclusion): dynamic `INCLUDE_TARGET_PROCESS_TREE`
    /// aggregation over active non-excluded audio sessions, mixed in real time without muting Windows.
    ModeBMultiExcludeMix {
        excluded_apps: Vec<String>,
        included_pids: Vec<u32>,
    },
    /// Fallback when running on Windows 10 < build 20348 where process loopback is unavailable.
    UnsupportedFallback(String),
}

impl AudioRoutingStrategy {
    pub fn summary(&self) -> String {
        match self {
            Self::Disabled => "Áudio do sistema desligado".into(),
            Self::ModeASingleApp { app_label, pids } => {
                format!("Modo A · Somente {app_label} ({} árvore(s))", pids.len())
            }
            Self::ModeBEndpointLoopback => "Modo B · Sistema completo (WASAPI Loopback)".into(),
            Self::ModeBNativeExclude {
                excluded_app,
                excluded_pid,
            } => format!(
                "Modo B · Sistema excluindo {excluded_app} (PID {excluded_pid}, exclusão nativa)"
            ),
            Self::ModeBMultiExcludeMix {
                excluded_apps,
                included_pids,
            } => format!(
                "Modo B · Excluindo {} app(s) [{}] · {} fonte(s) ativa(s)",
                excluded_apps.len(),
                excluded_apps.join(", "),
                included_pids.len()
            ),
            Self::UnsupportedFallback(reason) => reason.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct AudioEngineStatus {
    pub strategy: AudioRoutingStrategy,
    pub mic_active: bool,
    pub warning: Option<String>,
}

#[derive(Debug, Clone)]
pub enum AudioCommand {
    UpdateSettings(AudioSettings),
    /// Notify the audio engine when the captured window changes (for Mode A follow-window).
    SetCapturedWindowPid {
        pid: Option<u32>,
        exe_name: Option<String>,
    },
    Stop,
}

pub struct AudioEngine {
    cmd_tx: Sender<AudioCommand>,
    packet_rx: Receiver<EncodedAudioPacket>,
    params: Arc<MixerParams>,
    meters: Arc<AudioMeters>,
    status: Arc<RwLock<AudioEngineStatus>>,
    stop_flag: Arc<AtomicBool>,
    mixer: Option<RealtimeMixer>,
    supervisor: Option<JoinHandle<()>>,
}

impl AudioEngine {
    pub fn start(
        settings: AudioSettings,
        captured_window_pid: Option<u32>,
        captured_window_exe: Option<String>,
    ) -> Result<Self, AudioError> {
        let params = Arc::new(MixerParams::default());
        apply_params(&params, &settings);

        let meters = Arc::new(AudioMeters::default());
        let mixer = RealtimeMixer::start(
            settings.opus_bitrate_kbps,
            Arc::clone(&params),
            Arc::clone(&meters),
        )?;

        let mixer_ctrl = mixer.control_sender();
        let packet_rx = mixer.packet_receiver();

        let (cmd_tx, cmd_rx) = crossbeam_channel::bounded(32);
        let status = Arc::new(RwLock::new(AudioEngineStatus {
            strategy: AudioRoutingStrategy::Disabled,
            mic_active: false,
            warning: None,
        }));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let status_c = Arc::clone(&status);
        let params_c = Arc::clone(&params);
        let stop_c = Arc::clone(&stop_flag);

        let supervisor = std::thread::Builder::new()
            .name("chulives-audio-sup".into())
            .spawn(move || {
                run_supervisor(
                    settings,
                    captured_window_pid,
                    captured_window_exe,
                    cmd_rx,
                    mixer_ctrl,
                    params_c,
                    status_c,
                    stop_c,
                );
            })
            .map_err(|e| AudioError::Wasapi(format!("spawn audio supervisor: {e}")))?;

        Ok(Self {
            cmd_tx,
            packet_rx,
            params,
            meters,
            status,
            stop_flag,
            mixer: Some(mixer),
            supervisor: Some(supervisor),
        })
    }

    pub fn update_settings(&self, settings: AudioSettings) {
        apply_params(&self.params, &settings);
        let _ = self.cmd_tx.try_send(AudioCommand::UpdateSettings(settings));
    }

    pub fn set_captured_window(&self, pid: Option<u32>, exe_name: Option<String>) {
        let _ = self
            .cmd_tx
            .try_send(AudioCommand::SetCapturedWindowPid { pid, exe_name });
    }

    pub fn params(&self) -> &Arc<MixerParams> {
        &self.params
    }

    pub fn meters(&self) -> &Arc<AudioMeters> {
        &self.meters
    }

    pub fn status(&self) -> AudioEngineStatus {
        self.status.read().clone()
    }

    pub fn packet_receiver(&self) -> Receiver<EncodedAudioPacket> {
        self.packet_rx.clone()
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        let _ = self.cmd_tx.try_send(AudioCommand::Stop);
        if let Some(sup) = self.supervisor.take() {
            let _ = sup.join();
        }
        if let Some(mut mixer) = self.mixer.take() {
            mixer.stop();
        }
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn apply_params(params: &MixerParams, s: &AudioSettings) {
    params.set_desktop_gain(s.desktop_volume);
    params.set_desktop_muted(s.desktop_muted);
    params.set_mic_gain(s.mic_volume);
    params.set_mic_muted(s.mic_muted || !s.mic_enabled);
    params.set_master_gain(s.master_volume);
    params.set_mix_mic_into_screen(s.mic_enabled);
}

struct ActiveCaptureSlot {
    input_id: u64,
    kind: WasapiCaptureKind,
    stream: WasapiCaptureStream,
}

#[allow(clippy::too_many_arguments)]
fn run_supervisor(
    mut settings: AudioSettings,
    mut window_pid: Option<u32>,
    mut window_exe: Option<String>,
    cmd_rx: Receiver<AudioCommand>,
    mixer_ctrl: Sender<MixerControl>,
    params: Arc<MixerParams>,
    status: Arc<RwLock<AudioEngineStatus>>,
    stop_flag: Arc<AtomicBool>,
) {
    let (dev_tx, dev_rx) = crossbeam_channel::bounded::<DeviceEvent>(32);
    let _watcher = DeviceNotificationWatcher::start(dev_tx);

    let mut next_input_id = 1u64;
    let mut desktop_slots: HashMap<String, ActiveCaptureSlot> = HashMap::new();
    let mut mic_slot: Option<ActiveCaptureSlot> = None;

    let mut last_reconcile = Instant::now() - Duration::from_secs(10);
    let mut dirty = true;

    while !stop_flag.load(Ordering::Relaxed) {
        // Drain settings/window commands.
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                AudioCommand::UpdateSettings(next) => {
                    let bitrate_changed = next.opus_bitrate_kbps != settings.opus_bitrate_kbps;
                    apply_params(&params, &next);
                    if bitrate_changed {
                        let _ = mixer_ctrl
                            .try_send(MixerControl::SetBitrateKbps(next.opus_bitrate_kbps));
                    }
                    settings = next;
                    dirty = true;
                }
                AudioCommand::SetCapturedWindowPid { pid, exe_name } => {
                    if pid != window_pid || exe_name != window_exe {
                        window_pid = pid;
                        window_exe = exe_name;
                        dirty = true;
                    }
                }
                AudioCommand::Stop => {
                    stop_flag.store(true, Ordering::SeqCst);
                    break;
                }
            }
        }
        if stop_flag.load(Ordering::Relaxed) {
            break;
        }

        // React to Windows hot-plug / default-device change events.
        while let Ok(evt) = dev_rx.try_recv() {
            tracing::info!(event = ?evt, "Windows audio device topology changed; reconciling streams");
            dirty = true;
        }

        // Drop dead streams (e.g. closed app or unplugged USB mic) so reconciliation rebuilds cleanly.
        let mut dead_desktop = Vec::new();
        for (k, slot) in &desktop_slots {
            if !slot.stream.is_alive() {
                dead_desktop.push(k.clone());
            }
        }
        for k in dead_desktop {
            if let Some(mut slot) = desktop_slots.remove(&k) {
                slot.stream.stop();
                let _ = mixer_ctrl.try_send(MixerControl::RemoveInput(slot.input_id));
            }
            dirty = true;
        }
        if let Some(ref slot) = mic_slot {
            if !slot.stream.is_alive() {
                if let Some(mut dead) = mic_slot.take() {
                    dead.stream.stop();
                    let _ = mixer_ctrl.try_send(MixerControl::RemoveInput(dead.input_id));
                }
                dirty = true;
            }
        }

        // Periodic dynamic reconciliation (every 600ms in Mode A / Multi-Exclude Mode B so newly
        // spawned apps/child processes are discovered automatically without busy polling).
        let needs_periodic = matches!(
            settings.mode,
            AudioCaptureMode::SingleApp | AudioCaptureMode::SystemWithExclusions
        );
        if dirty || (needs_periodic && last_reconcile.elapsed() >= Duration::from_millis(600)) {
            dirty = false;
            last_reconcile = Instant::now();

            let (desired_desktop, strategy, warning) =
                compute_desktop_plan(&settings, window_pid, window_exe.as_deref());

            reconcile_desktop_slots(
                &mut desktop_slots,
                desired_desktop,
                &mixer_ctrl,
                &mut next_input_id,
            );

            let mic_warn =
                reconcile_mic_slot(&mut mic_slot, &settings, &mixer_ctrl, &mut next_input_id);

            let mut guard = status.write();
            guard.strategy = strategy;
            guard.mic_active = mic_slot.is_some();
            guard.warning = warning.or(mic_warn);
        }

        std::thread::sleep(Duration::from_millis(50));
    }

    // Clean teardown: release all WASAPI clients and mixer inputs immediately.
    for (_, mut slot) in desktop_slots.drain() {
        slot.stream.stop();
        let _ = mixer_ctrl.try_send(MixerControl::RemoveInput(slot.input_id));
    }
    if let Some(mut slot) = mic_slot.take() {
        slot.stream.stop();
        let _ = mixer_ctrl.try_send(MixerControl::RemoveInput(slot.input_id));
    }
    let _ = mixer_ctrl.try_send(MixerControl::ClearRole(BusRole::Desktop));
    let _ = mixer_ctrl.try_send(MixerControl::ClearRole(BusRole::Microphone));
}

fn compute_desktop_plan(
    settings: &AudioSettings,
    window_pid: Option<u32>,
    window_exe: Option<&str>,
) -> (
    HashMap<String, WasapiCaptureKind>,
    AudioRoutingStrategy,
    Option<String>,
) {
    let mut desired = HashMap::new();
    let supports_proc = chulives_core::winver::detect_windows_version().supports_process_loopback();

    match settings.mode {
        AudioCaptureMode::Off => (desired, AudioRoutingStrategy::Disabled, None),

        AudioCaptureMode::SingleApp => {
            if !supports_proc {
                return (
                    desired,
                    AudioRoutingStrategy::UnsupportedFallback(
                        "Captura por aplicativo requer Windows 10 (build 20348+) ou Windows 11."
                            .into(),
                    ),
                    Some("Modo A indisponível nesta versão do Windows.".into()),
                );
            }

            let tree = ProcessTree::capture_snapshot();
            let (label, roots) = if let Some(ref explicit_exe) = settings.target_app_exe {
                if !explicit_exe.trim().is_empty() && !settings.follow_captured_window {
                    (explicit_exe.clone(), tree.roots_for_exe(explicit_exe))
                } else if let Some(pid) = window_pid {
                    let (exe, r) = tree.roots_for_window_pid(pid);
                    (
                        exe.or_else(|| window_exe.map(str::to_string))
                            .unwrap_or_else(|| format!("PID {pid}")),
                        r,
                    )
                } else {
                    (explicit_exe.clone(), tree.roots_for_exe(explicit_exe))
                }
            } else if let Some(pid) = window_pid {
                let (exe, r) = tree.roots_for_window_pid(pid);
                (
                    exe.or_else(|| window_exe.map(str::to_string))
                        .unwrap_or_else(|| format!("PID {pid}")),
                    r,
                )
            } else {
                return (
                    desired,
                    AudioRoutingStrategy::ModeASingleApp {
                        app_label: "Nenhum app selecionado".into(),
                        pids: Vec::new(),
                    },
                    Some("Selecione uma janela ou aplicativo para capturar o áudio.".into()),
                );
            };

            if roots.is_empty() {
                return (
                    desired,
                    AudioRoutingStrategy::ModeASingleApp {
                        app_label: label.clone(),
                        pids: Vec::new(),
                    },
                    Some(format!("Aguardando processo ativo de {label}...")),
                );
            }

            for &pid in &roots {
                desired.insert(
                    format!("inc:{pid}"),
                    WasapiCaptureKind::ProcessIncludeTree { pid },
                );
            }
            (
                desired,
                AudioRoutingStrategy::ModeASingleApp {
                    app_label: label,
                    pids: roots,
                },
                None,
            )
        }

        AudioCaptureMode::SystemWithExclusions => {
            let excluded: Vec<String> = settings
                .excluded_apps
                .iter()
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .collect();

            if excluded.is_empty() {
                desired.insert(
                    format!("loopback:{:?}", settings.output_device_id),
                    WasapiCaptureKind::EndpointLoopback {
                        device_id: settings.output_device_id.clone(),
                    },
                );
                return (desired, AudioRoutingStrategy::ModeBEndpointLoopback, None);
            }

            if !supports_proc {
                // Fallback gracefully to full endpoint loopback with an explicit warning.
                desired.insert(
                    format!("loopback:{:?}", settings.output_device_id),
                    WasapiCaptureKind::EndpointLoopback {
                        device_id: settings.output_device_id.clone(),
                    },
                );
                return (
                    desired,
                    AudioRoutingStrategy::UnsupportedFallback(
                        "Exclusão por app requer Windows 10 build 20348+ / Windows 11; usando loopback completo."
                            .into(),
                    ),
                    Some("Sistema operacional sem suporte a Process Loopback.".into()),
                );
            }

            let tree = ProcessTree::capture_snapshot();

            // Resolve every excluded app to its currently running process-tree roots.
            let mut active_excluded_roots = Vec::new();
            let mut active_excluded_names = Vec::new();
            for exe in &excluded {
                let roots = tree.roots_for_exe(exe);
                if !roots.is_empty() {
                    active_excluded_names.push(exe.clone());
                    active_excluded_roots.extend(roots);
                }
            }
            let dedup_excluded = tree.deduplicate_roots(&active_excluded_roots);

            // Case B0b: None of the excluded apps are currently running -> full endpoint loopback!
            if dedup_excluded.is_empty() {
                desired.insert(
                    format!("loopback:{:?}", settings.output_device_id),
                    WasapiCaptureKind::EndpointLoopback {
                        device_id: settings.output_device_id.clone(),
                    },
                );
                return (desired, AudioRoutingStrategy::ModeBEndpointLoopback, None);
            }

            // Case B1: Exactly ONE active excluded process-tree root (e.g. Discord only!).
            // Use native `PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE`:
            // captures ALL other system audio (even new apps immediately) while keeping the
            // excluded app 100% audible to the user locally!
            if dedup_excluded.len() == 1 {
                let pid = dedup_excluded[0];
                let app_name = active_excluded_names
                    .first()
                    .cloned()
                    .unwrap_or_else(|| format!("PID {pid}"));
                desired.insert(
                    format!("exc:{pid}"),
                    WasapiCaptureKind::ProcessExcludeTree { pid },
                );
                let note = if settings.output_device_id.is_some() {
                    Some(
                        "Nota do Windows: a exclusão nativa por processo captura todas as saídas de áudio do sistema."
                            .into(),
                    )
                } else {
                    None
                };
                return (
                    desired,
                    AudioRoutingStrategy::ModeBNativeExclude {
                        excluded_app: app_name,
                        excluded_pid: pid,
                    },
                    note,
                );
            }

            // Case B2: Multiple active excluded process trees (e.g. Discord + Spotify + Chrome).
            // Because Windows' `AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS` only accepts ONE TargetProcessId,
            // we dynamically capture each active NON-excluded WASAPI audio session's process tree
            // individually and mix them in real time without ever muting excluded apps in Windows!
            let session_pids = active_audio_session_pids(settings.output_device_id.as_deref());
            let included_roots =
                tree.non_excluded_roots(&session_pids, &excluded, std::process::id());
            for &pid in &included_roots {
                desired.insert(
                    format!("inc:{pid}"),
                    WasapiCaptureKind::ProcessIncludeTree { pid },
                );
            }
            (
                desired,
                AudioRoutingStrategy::ModeBMultiExcludeMix {
                    excluded_apps: active_excluded_names,
                    included_pids: included_roots,
                },
                None,
            )
        }
    }
}

fn reconcile_desktop_slots(
    slots: &mut HashMap<String, ActiveCaptureSlot>,
    desired: HashMap<String, WasapiCaptureKind>,
    mixer_ctrl: &Sender<MixerControl>,
    next_input_id: &mut u64,
) {
    let desired_keys: HashSet<String> = desired.keys().cloned().collect();
    let to_remove: Vec<String> = slots
        .keys()
        .filter(|k| !desired_keys.contains(*k))
        .cloned()
        .collect();

    for key in to_remove {
        if let Some(mut old) = slots.remove(&key) {
            old.stream.stop();
            let _ = mixer_ctrl.try_send(MixerControl::RemoveInput(old.input_id));
        }
    }

    for (key, kind) in desired {
        if slots.contains_key(&key) {
            continue;
        }
        let rb = ringbuf::HeapRb::<f32>::new(SOURCE_RING_CAPACITY);
        let (prod, cons) = ringbuf::traits::Split::split(rb);
        match WasapiCaptureStream::start(kind.clone(), prod) {
            Ok(stream) => {
                let id = *next_input_id;
                *next_input_id += 1;
                let _ = mixer_ctrl.try_send(MixerControl::AddInput(MixerInput {
                    id,
                    role: BusRole::Desktop,
                    consumer: cons,
                }));
                slots.insert(
                    key,
                    ActiveCaptureSlot {
                        input_id: id,
                        kind,
                        stream,
                    },
                );
            }
            Err(err) => {
                tracing::warn!(kind = ?kind, error = %err, "failed to open WASAPI desktop source");
            }
        }
    }
}

fn reconcile_mic_slot(
    slot: &mut Option<ActiveCaptureSlot>,
    settings: &AudioSettings,
    mixer_ctrl: &Sender<MixerControl>,
    next_input_id: &mut u64,
) -> Option<String> {
    if !settings.mic_enabled {
        if let Some(mut old) = slot.take() {
            old.stream.stop();
            let _ = mixer_ctrl.try_send(MixerControl::RemoveInput(old.input_id));
        }
        return None;
    }

    let wanted = WasapiCaptureKind::Microphone {
        device_id: settings.mic_device_id.clone(),
    };

    if let Some(existing) = slot.as_ref() {
        if existing.kind == wanted && existing.stream.is_alive() {
            return None;
        }
    }

    if let Some(mut old) = slot.take() {
        old.stream.stop();
        let _ = mixer_ctrl.try_send(MixerControl::RemoveInput(old.input_id));
    }

    let rb = ringbuf::HeapRb::<f32>::new(SOURCE_RING_CAPACITY);
    let (prod, cons) = ringbuf::traits::Split::split(rb);
    match WasapiCaptureStream::start(wanted.clone(), prod) {
        Ok(stream) => {
            let id = *next_input_id;
            *next_input_id += 1;
            let _ = mixer_ctrl.try_send(MixerControl::AddInput(MixerInput {
                id,
                role: BusRole::Microphone,
                consumer: cons,
            }));
            *slot = Some(ActiveCaptureSlot {
                input_id: id,
                kind: wanted,
                stream,
            });
            None
        }
        Err(err) => {
            tracing::warn!(error = %err, "microphone capture unavailable");
            Some(format!("Microfone indisponível: {err}"))
        }
    }
}
