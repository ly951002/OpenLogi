use super::*;
use minisign::KeyPair;
use openlogi_core::config::Config;
use serde_json::{Value, json};
use std::fs;

const MSI: InstallationSource = InstallationSource::WindowsMsi;
const ZIP: InstallationSource = InstallationSource::WindowsPortable;
const BYTES: &[u8] = b"OpenLogi test package";

fn sign(pair: &KeyPair, bytes: &[u8]) -> String {
    minisign::sign(Some(&pair.pk), &pair.sk, bytes, None, None)
        .unwrap()
        .to_string()
}

fn fixture() -> (Trust, KeyPair, Value) {
    version_fixture("0.9.1", "0.9.2")
}

fn version_fixture(current: &str, version: &str) -> (Trust, KeyPair, Value) {
    patch_fixture(current, version, 0)
}

fn patch_fixture(current: &str, version: &str, patch: u16) -> (Trust, KeyPair, Value) {
    let pair = KeyPair::generate_unencrypted_keypair().unwrap();
    let trust = Trust::new(Some(UPDATE_BASE_URL), Some(&pair.pk.to_base64()), current).unwrap();
    let suffix = if patch == 0 {
        String::new()
    } else {
        format!(".{patch}")
    };
    let tag = format!("v{version}-custom{suffix}");
    let assets = ["msi", "zip"].map(|format| {
        let name = format!("OpenLogi-{version}-custom{suffix}-x64.{format}");
        json!({"os":"windows", "arch":"x86_64", "format":format, "name":name,
            "url":format!("{RELEASES_URL}/download/{tag}/{name}"),
            "sha256":format!("{:x}",Sha256::digest(BYTES)), "size": BYTES.len(),
            "signature":sign(&pair, BYTES)})
    });
    (
        trust,
        pair,
        json!({"schema_version":1, "channel":"stable", "tag":tag,
        "version":version, "custom_patch":patch, "release_url":format!("{RELEASES_URL}/tag/{tag}"), "assets":assets}),
    )
}

fn signed(pair: &KeyPair, data: &Value) -> SignedFeed {
    let json = serde_json::to_vec(data).unwrap();
    SignedFeed {
        signature: sign(pair, &json).into_bytes(),
        json,
    }
}

#[test]
fn missing_configuration_and_offsite_redirects_fail_closed() {
    let (_, pair, _) = fixture();
    let key = pair.pk.to_base64();
    for source in [None, Some(""), Some("https://updates.openlogi.org")] {
        assert!(
            Trust::new(source, Some(&key), "1.0.0").is_err(),
            "错误更新源"
        );
    }
    for public in [None, Some(""), Some("invalid")] {
        assert!(
            Trust::new(Some(UPDATE_BASE_URL), public, "1.0.0").is_err(),
            "错误公钥"
        );
    }
    assert!(allowed_redirect(
        "https://release-assets.githubusercontent.com/path?signature=x"
    ));
    for url in [
        "https://updates.openlogi.org",
        "https://release-assets.githubusercontent.com.example.com/",
        "http://release-assets.githubusercontent.com/",
        "https://release-assets.githubusercontent.com@evil.test/",
    ] {
        assert!(!allowed_redirect(url));
    }
}

#[test]
fn only_the_custom_stable_urls_are_requested_even_when_offline() {
    let (trust, pair, data) = fixture();
    let feed = signed(&pair, &data);
    let urls = [
        "https://ly951002.github.io/OpenLogi/channels/stable/latest.json",
        "https://ly951002.github.io/OpenLogi/channels/stable/latest.json.minisig",
    ];
    let mut seen = Vec::new();
    let result = trust
        .check(MSI, |url| {
            seen.push(url.to_owned());
            if url == urls[0] {
                Ok(feed.json.clone())
            } else {
                Ok(feed.signature.clone())
            }
        })
        .unwrap()
        .unwrap();
    assert_eq!(seen, urls);
    assert_eq!(result.version.to_string(), "0.9.2");
    seen.clear();
    let offline = trust.check(MSI, |url| {
        seen.push(url.to_owned());
        bail!("离线")
    });
    assert!(offline.is_err(), "断网时应停止");
    assert_eq!(seen, &urls[..1]);
}

#[test]
fn upstream_versions_compare_numerically_for_both_packages() {
    for (current, version, newer) in [
        ("0.9.1", "0.9.2", true),
        ("0.9.9", "0.10.0", true),
        ("0.10.0", "1.0.0", true),
        ("1.99.0", "2.0.0", true),
        ("2.0.0", "255.255.65535", true),
        ("0.9.1", "0.9.1", false),
        ("0.10.0", "0.9.9", false),
        ("1.0.2221", "0.9.1", false),
    ] {
        let (trust, pair, data) = version_fixture(current, version);
        for source in [MSI, ZIP] {
            let update = trust.select(signed(&pair, &data), source).unwrap();
            assert_eq!(update.is_some(), newer, "{current} / {version}");
        }
    }
}

#[test]
fn rejects_non_stable_or_out_of_range_versions_even_with_matching_names() {
    for version in [
        "0.9.2-beta.1",
        "0.9.2+local",
        "0.09.2",
        "256.0.0",
        "0.256.0",
        "0.9.65536",
    ] {
        let (trust, pair, data) = version_fixture("0.9.1", version);
        assert!(
            trust.select(signed(&pair, &data), MSI).is_err(),
            "{version}"
        );
    }
}

#[test]
fn only_signed_newer_custom_windows_builds_are_eligible() {
    let (trust, pair, data) = fixture();
    let mut bad = signed(&pair, &data);
    bad.json.push(b' ');
    assert!(trust.select(bad, MSI).is_err(), "被修改的清单");
    for (path, value) in [
        ("/assets/0/arch", "arm64"),
        ("/assets/0/os", "linux"),
        (
            "/assets/0/url",
            "https://github.com/AprilNEA/OpenLogi/releases/download/other/a.msi",
        ),
        ("/assets/0/name", "../app.msi"),
        (
            "/release_url",
            "https://github.com/AprilNEA/OpenLogi/releases/tag/v0.9.2-custom",
        ),
        ("/channel", "beta"),
        ("/version", "1.0.12-beta.1"),
        ("/version", "1.0.65536"),
        ("/tag", "v1.0.12"),
    ] {
        let mut changed = data.clone();
        *changed.pointer_mut(path).unwrap() = json!(value);
        assert!(
            trust.select(signed(&pair, &changed), MSI).is_err(),
            "{path}"
        );
    }
    for tag in ["v0.9.2", "v0.9.3-custom", "custom-20261231-001122334455"] {
        let mut wrong = data.clone();
        wrong["tag"] = json!(tag);
        wrong["release_url"] = json!(format!("{RELEASES_URL}/tag/{tag}"));
        let name = wrong["assets"][0]["name"].as_str().unwrap();
        wrong["assets"][0]["url"] = json!(format!("{RELEASES_URL}/download/{tag}/{name}"));
        assert!(trust.select(signed(&pair, &wrong), MSI).is_err(), "{tag}");
    }
}

#[test]
fn portable_and_unknown_never_stage_an_msi() {
    let (trust, pair, data) = fixture();
    let root = tempfile::tempdir().unwrap();
    for source in [ZIP, InstallationSource::Unknown] {
        let candidate = trust.select(signed(&pair, &data), source).unwrap().unwrap();
        assert_eq!(candidate.package.url, data["assets"][1]["url"]);
        assert!(
            pending::stage(root.path(), &trust, &candidate, BYTES, Request::Manual).is_err(),
            "禁止自动安装"
        );
    }
    assert!(!root.path().join("pending").exists());
}

#[test]
fn installer_path_uses_windows_separators() {
    let path = pending::root().unwrap().join("pending").join("update.msi");
    assert!(!path.as_os_str().to_string_lossy().contains('/'));
}

#[test]
fn both_checks_are_required_and_repeated_after_restart() {
    let (trust, pair, mut data) = fixture();
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("pending");
    let candidate = trust.select(signed(&pair, &data), MSI).unwrap().unwrap();
    assert!(
        pending::stage(root.path(), &trust, &candidate, b"invalid", Request::Manual).is_err(),
        "错误摘要"
    );
    data["assets"][0]["signature"] = json!(sign(&pair, b"other"));
    let wrong = trust.select(signed(&pair, &data), MSI).unwrap().unwrap();
    assert!(
        pending::stage(root.path(), &trust, &wrong, BYTES, Request::Manual).is_err(),
        "错误签名"
    );
    assert!(!dir.exists());
    pending::stage(root.path(), &trust, &candidate, BYTES, Request::Automatic).unwrap();
    let mut settings = Config::ephemeral().app_settings;
    for (check, install) in [(false, false), (false, true), (true, false), (true, true)] {
        settings.check_for_updates = check;
        settings.auto_install_updates = install;
        assert_eq!(
            pending::ready(&dir, &trust, &settings, MSI)
                .unwrap()
                .is_some(),
            check && install
        );
    }
    assert!(
        pending::ready(&dir, &trust, &settings, ZIP)
            .unwrap()
            .is_none()
    );
    let next = Trust::new(Some(UPDATE_BASE_URL), Some(&pair.pk.to_base64()), "0.9.2").unwrap();
    assert!(
        pending::ready(&dir, &next, &settings, MSI)
            .unwrap()
            .is_none()
    );
    fs::write(dir.join("update.msi"), b"invalid").unwrap();
    assert!(
        pending::ready(&dir, &trust, &settings, MSI).is_err(),
        "重启时必须再次验证"
    );
}

/// 用真实打包脚本生成的文件验证跨语言兼容性。测试不调用安装程序。
#[test]
#[ignore = "需提供本地签名文件目录、测试公钥和旧版本号"]
fn signed_release_from_disk() {
    let dir = std::path::PathBuf::from(std::env::var_os("OPENLOGI_TEST_DIST").unwrap());
    let key = std::env::var("OPENLOGI_TEST_PUBLIC_KEY").unwrap();
    let old = std::env::var("OPENLOGI_TEST_PREVIOUS_VERSION").unwrap();
    let trust = Trust::new(Some(UPDATE_BASE_URL), Some(&key), &old).unwrap();
    let root = tempfile::tempdir().unwrap();
    for source in [MSI, ZIP] {
        let feed = SignedFeed {
            json: fs::read(dir.join("latest.json")).unwrap(),
            signature: fs::read(dir.join("latest.json.minisig")).unwrap(),
        };
        let candidate = trust.select(feed, source).unwrap().unwrap();
        let bytes = fs::read(dir.join(&candidate.package.name)).unwrap();
        trust.verify(&candidate.package, &bytes).unwrap();
        if source == MSI {
            pending::stage(root.path(), &trust, &candidate, &bytes, Request::Manual).unwrap();
            assert_eq!(
                pending::ready(
                    &root.path().join("pending"),
                    &trust,
                    &Config::ephemeral().app_settings,
                    source
                )
                .unwrap(),
                Some(candidate.package.sha256)
            );
        }
        println!(
            "{} -> {} {}",
            old, candidate.version, candidate.package.name
        );
    }
}

#[test]
fn custom_windows_never_follows_upstream_or_beta() {
    use super::super::{followed_channel, manifest_host};
    let mut config = Config::ephemeral();
    config.app_settings.update_channel = Some(UpdateChannel::Beta);
    assert_eq!(
        followed_channel(Some(&config.app_settings)),
        UpdateChannel::Stable
    );
    assert_eq!(manifest_host().unwrap(), "ly951002.github.io");
    assert_eq!(
        openlogi_core::brand::RELEASES_URL,
        "https://github.com/ly951002/OpenLogi/releases"
    );
}

#[test]
fn custom_patch_is_newer_on_the_same_upstream() {
    let (trust, pair, data) = patch_fixture("0.9.1", "0.9.1", 1);
    for source in [MSI, ZIP] {
        let update = trust.select(signed(&pair, &data), source).unwrap().unwrap();
        assert_eq!(update.version.to_string(), "0.9.1-custom.1");
    }
}

#[test]
fn upstream_version_takes_precedence_over_custom_patch() {
    for (upstream, patch, newer) in [
        ("0.9.0", 65535, false),
        ("0.9.1", 0, false),
        ("0.9.1", 8, false),
        ("0.9.1", 9, false),
        ("0.9.1", 10, true),
        ("0.9.2", 0, true),
    ] {
        let (mut trust, pair, mut data) = patch_fixture("0.9.1", upstream, patch);
        trust.current_patch = 9;
        if patch == 0 {
            data.as_object_mut().unwrap().remove("custom_patch");
        }
        for source in [MSI, ZIP] {
            let update = trust.select(signed(&pair, &data), source).unwrap();
            assert_eq!(update.is_some(), newer, "{upstream} custom.{patch}");
        }
    }
}

#[test]
fn signed_patch_must_match_tag_and_package() {
    let (trust, pair, data) = patch_fixture("0.9.1", "0.9.1", 1);
    for (path, value) in [
        ("/custom_patch", json!(2)),
        ("/custom_patch", json!(65536)),
        ("/tag", json!("v0.9.1-custom.01")),
        ("/assets/0/name", json!("OpenLogi-0.9.1-custom-x64.msi")),
    ] {
        let mut bad = data.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(
            trust.select(signed(&pair, &bad), MSI).is_err(),
            "错误的补丁字段 {path}"
        );
    }
}
