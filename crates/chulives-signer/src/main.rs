//! CLI tool for generating Ed25519 updater keypairs and signing `latest.json`
//! release manifests in GitHub Actions (using `CHULIVES_UPDATER_PRIVATE_KEY`).

use std::env;
use std::fs;
use std::path::PathBuf;

use base64::Engine;
use chulives_updater::manifest::{
    compute_sha256_file, verify_manifest_signature, ReleaseManifest, SignedManifestEnvelope,
};
use ed25519_dalek::{Signer, SigningKey};

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        std::process::exit(1);
    }

    match args[1].as_str() {
        "keygen" => run_keygen(),
        "sign" => run_sign(&args[2..]),
        "verify" => run_verify(&args[2..]),
        _ => {
            print_usage();
            std::process::exit(1);
        }
    }
}

fn print_usage() {
    eprintln!(
        "CHULIVES Updater Signer\n\
         Commands:\n\
           chulives-signer keygen\n\
           chulives-signer sign --version <v> --installer <path> --url <https://...> [--notes <text>] [--out <latest.json>]\n\
             (reads Base64 32-byte Ed25519 private key from CHULIVES_UPDATER_PRIVATE_KEY env var)\n\
           chulives-signer verify --manifest <latest.json> --pubkey <base64>"
    );
}

fn run_keygen() {
    let mut rng = rand::rngs::OsRng;
    let signing = SigningKey::generate(&mut rng);
    let priv_b64 = base64::engine::general_purpose::STANDARD.encode(signing.to_bytes());
    let pub_b64 =
        base64::engine::general_purpose::STANDARD.encode(signing.verifying_key().to_bytes());
    println!("CHULIVES_UPDATER_PRIVATE_KEY (save ONLY in GitHub Secrets):");
    println!("{priv_b64}");
    println!();
    println!("CHULIVES_UPDATER_PUBLIC_KEY (embed in release builds / GitHub Variables):");
    println!("{pub_b64}");
}

fn run_sign(args: &[String]) {
    let mut version = String::new();
    let mut installer_path = PathBuf::new();
    let mut installer_url = String::new();
    let mut notes = String::from("Atualização automática CHULIVES");
    let mut out_path = PathBuf::from("latest.json");

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--version" => {
                i += 1;
                version = args.get(i).cloned().unwrap_or_default();
            }
            "--installer" => {
                i += 1;
                installer_path = PathBuf::from(args.get(i).cloned().unwrap_or_default());
            }
            "--url" => {
                i += 1;
                installer_url = args.get(i).cloned().unwrap_or_default();
            }
            "--notes" => {
                i += 1;
                notes = args.get(i).cloned().unwrap_or_default();
            }
            "--out" => {
                i += 1;
                out_path = PathBuf::from(args.get(i).cloned().unwrap_or_default());
            }
            other => {
                eprintln!("Unknown argument: {other}");
                std::process::exit(1);
            }
        }
        i += 1;
    }

    if version.is_empty() || !installer_path.exists() || installer_url.is_empty() {
        eprintln!("Missing required flags (--version, --installer, --url)");
        std::process::exit(1);
    }

    let priv_b64 = env::var("CHULIVES_UPDATER_PRIVATE_KEY").unwrap_or_else(|_| {
        eprintln!("CHULIVES_UPDATER_PRIVATE_KEY environment variable is required");
        std::process::exit(1);
    });
    let priv_bytes = base64::engine::general_purpose::STANDARD
        .decode(priv_b64.trim())
        .expect("invalid base64 private key");
    let key_arr: [u8; 32] = priv_bytes.try_into().expect("private key must be 32 bytes");
    let signing_key = SigningKey::from_bytes(&key_arr);

    let sha256 = compute_sha256_file(&installer_path).expect("failed to hash installer");
    let size = fs::metadata(&installer_path)
        .expect("failed to stat installer")
        .len();
    let installer_name = installer_path
        .file_name()
        .expect("installer filename")
        .to_string_lossy()
        .to_string();

    let manifest = ReleaseManifest {
        version: version.trim_start_matches('v').to_string(),
        published_at: chrono::Utc::now().to_rfc3339(),
        notes,
        target: "windows-x86_64".into(),
        installer_name,
        installer_url,
        installer_sha256: sha256,
        installer_size: size,
        portable_name: None,
        portable_url: None,
        portable_sha256: None,
        min_windows_build: 17134,
    };

    let sig = signing_key.sign(&manifest.canonical_signing_payload());
    let envelope = SignedManifestEnvelope {
        manifest,
        signature_ed25519: base64::engine::general_purpose::STANDARD.encode(sig.to_bytes()),
    };

    let pub_b64 =
        base64::engine::general_purpose::STANDARD.encode(signing_key.verifying_key().to_bytes());
    verify_manifest_signature(&envelope, &pub_b64).expect("self-verification failed");

    let json = serde_json::to_string_pretty(&envelope).expect("serialize envelope");
    fs::write(&out_path, json).expect("write latest.json");
    println!("Signed manifest written to {}", out_path.display());
}

fn run_verify(args: &[String]) {
    let mut manifest_path = PathBuf::new();
    let mut pub_b64 = String::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--manifest" => {
                i += 1;
                manifest_path = PathBuf::from(args.get(i).cloned().unwrap_or_default());
            }
            "--pubkey" => {
                i += 1;
                pub_b64 = args.get(i).cloned().unwrap_or_default();
            }
            _ => {}
        }
        i += 1;
    }

    let raw = fs::read_to_string(&manifest_path).expect("read manifest");
    let env: SignedManifestEnvelope = serde_json::from_str(&raw).expect("parse manifest");
    verify_manifest_signature(&env, &pub_b64).expect("SIGNATURE INVALID");
    println!(
        "OK: valid Ed25519 signature for CHULIVES v{}",
        env.manifest.version
    );
}
