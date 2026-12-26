use serde_json::json;
use std::fs;
use std::path::Path;
use studio::episode;
use studio::maestro::{self, Capture};

const LIST: &str = "# Requirement\n## Suara\n- [ ] Percakapan dua orang\n## Layar\n- [ ] **1. Beranda** (wajib): Tahan 2 detik.\n- [x] **2. Kamus**\n- [ ] **3. Profil**\n- [x] **4. Foto** Berkas: `input/lama.png`.\n- [ ] **Take suara** dari ElevenLabs.\n";

fn episode(root: &Path) -> episode::Episode {
    let dir = root.join("videos/42_contoh");
    fs::create_dir_all(dir.join("input")).unwrap();
    fs::write(dir.join("requirement.md"), LIST).unwrap();
    episode::load(&dir).unwrap()
}

fn request(ep: &episode::Episode, what: Capture, index: Option<usize>) -> Option<String> {
    maestro::prompt(ep, what, index, Path::new("Studio Dev"))
}

#[test]
fn a_batch_skips_voice_and_finished_rows_but_recovers_lost_screens() {
    let temp = tempfile::tempdir().unwrap();
    let ep = episode(temp.path());
    let batch = request(&ep, Capture::Missing, None).unwrap();
    for label in ["1. Beranda", "3. Profil", "4. Foto"] {
        assert!(batch.contains(label));
    }
    for label in ["2. Kamus", "Percakapan dua orang", "Take suara"] {
        assert!(!batch.contains(label));
    }
    assert!(request(&ep, Capture::Recording, Some(0)).is_none());
    let one = request(&ep, Capture::Recording, Some(1)).unwrap();
    assert!(one.contains("1. Beranda") && !one.contains("3. Profil"));
    assert!(one.contains("--maestro run KEY mp4 -") && one.contains("--maestro attach"));
}

#[test]
fn the_agent_can_choose_gestures_but_not_a_different_app_or_output() {
    let plan = json!({"before":[{"assertVisible":"Beranda"}],"record":[{"tapOn":"Cari"}, "scroll"]});
    let shot = maestro::flow(&plan, "png").unwrap();
    assert_eq!(
        shot,
        "appId: com.iamutaki.sambasku.staging\n---\n- assertVisible: \"Beranda\"\n- takeScreenshot: capture\n"
    );
    let video = maestro::flow(&plan, "mp4").unwrap();
    assert!(video.ends_with("- startRecording: capture\n- tapOn: \"Cari\"\n- scroll\n- stopRecording\n"));
    for step in [
        json!("launchApp"),
        json!({"runScript":"x"}),
        json!({"takeScreenshot":"other"}),
        json!({"tapOn":"${x}"}),
    ] {
        assert!(maestro::flow(&json!({"before":[{"assertVisible":"Beranda"},step]}), "png").is_err());
    }
    assert!(maestro::flow(&json!({"before":[]}), "mp4").is_err());
    assert!(maestro::flow(&plan, "wav").is_err());
}

#[test]
fn only_a_valid_portrait_capture_for_the_same_row_can_be_linked() {
    let temp = tempfile::tempdir().unwrap();
    let ep = episode(temp.path());
    let request = request(&ep, Capture::Screenshot, Some(1)).unwrap();
    let id = request
        .lines()
        .find(|line| line.contains("1. Beranda"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    let cache = temp.path().join("captures");
    fs::create_dir(&cache).unwrap();
    let path = cache.join(format!("{id}-sample.png"));
    let file = ep.dir.join("requirement.md");
    let attach = || maestro::attach(&cache, &ep.dir, id, &path);
    fs::write(&path, "broken").unwrap();
    assert!(attach().is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), LIST);
    image::RgbImage::new(12, 6).save(&path).unwrap();
    assert!(attach().is_err());
    image::RgbImage::new(24, 48).save(&path).unwrap();
    fs::write(&file, LIST.replace("Beranda", "Notifikasi")).unwrap();
    assert!(attach().is_err());
    assert_eq!(fs::read_dir(ep.dir.join("input")).unwrap().count(), 0);
    fs::write(&file, LIST).unwrap();
    let existing = ep.dir.join("input/01_beranda.png");
    fs::write(&existing, "prior").unwrap();
    assert_eq!(attach().unwrap(), "01_beranda_2.png");
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .contains("- [x] **1. Beranda** (wajib): Tahan 2 detik. Berkas: `input/01_beranda_2.png`.")
    );
    assert_eq!(fs::read_to_string(existing).unwrap(), "prior");
    assert!(path.exists());
    assert!(attach().is_err());
}

#[test]
fn a_retake_replaces_only_a_missing_studio_link() {
    let temp = tempfile::tempdir().unwrap();
    let ep = episode(temp.path());
    let checklist = ep.dir.join("requirement.md");
    fs::write(
        &checklist,
        LIST.replace("`input/lama.png`", "`input/lama.png`, `input/detail.mp4`"),
    )
    .unwrap();
    fs::write(ep.dir.join("input/detail.mp4"), "keep").unwrap();
    let ep = episode::load(&ep.dir).unwrap();
    let lost = ep.needs.iter().find(|n| n.label() == "Foto").unwrap();
    assert!(maestro::missing(lost));
    assert!(studio::needs::link_capture(&checklist, lost, &["baru.png".into()]).unwrap());
    let result = fs::read_to_string(checklist).unwrap();
    assert!(result.contains("`input/detail.mp4`") && result.contains("`input/baru.png`"));
    assert!(!result.contains("lama.png"));
}

#[test]
fn night_mode_and_the_app_theme_can_be_read_without_a_device() {
    assert!(maestro::night_is_on("Night mode: yes"));
    assert!(maestro::night_is_on("Night mode: true"));
    assert!(!maestro::night_is_on("Night mode: no"));
    let fresh = maestro::with_dark_theme("");
    assert!(fresh.contains("flutter.themeMode") && fresh.contains(">dark<"));
    let light = r#"<?xml version='1.0' encoding='utf-8' standalone='yes' ?>
<map>
    <string name="flutter.themeMode">light</string>
    <string name="other">keep</string>
</map>
"#;
    let dark = maestro::with_dark_theme(light);
    assert!(dark.contains("<string name=\"flutter.themeMode\">dark</string>"));
    assert!(!dark.contains(">light<"));
    assert!(dark.contains("keep"));
    let missing = maestro::with_dark_theme("<map>\n</map>\n");
    assert!(missing.contains("<string name=\"flutter.themeMode\">dark</string>"));
    let broken = maestro::with_dark_theme("not xml");
    assert!(broken.contains("</map>") && broken.contains(">dark<"));
    let unclosed = maestro::with_dark_theme("<map>\n    <string name=\"flutter.themeMode\">light\n</map>\n");
    assert!(unclosed.contains("<string name=\"flutter.themeMode\">dark</string>"));
    let no_open = maestro::with_dark_theme("name=\"flutter.themeMode\">light</string>\n</map>\n");
    assert!(no_open.contains("<string name=\"flutter.themeMode\">dark</string>"));
    let no_gt = maestro::with_dark_theme("<map>\n    <string name=\"flutter.themeMode\"\n</map>\n");
    assert!(no_gt.contains("<string name=\"flutter.themeMode\">dark</string>"));
}
