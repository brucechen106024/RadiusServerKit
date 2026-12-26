//! What a build is made of, and whether the artifacts on disk still match it.
use anyhow::{bail, Context, Result};
use rsk_core::sha256_file;
use std::{collections::BTreeMap, fs, path::Path};

// Hash the exact source and installer files used for this build, independent of Git.
pub(crate) const BUILD_INPUTS: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "VERSION",
    "crates",
    "apps",
    "webui",
    "scripts",
];
fn collect_files(root: &Path, relative: &Path, files: &mut BTreeMap<String, String>) -> Result<()> {
    let path = root.join(relative);
    let kind = fs::symlink_metadata(&path)
        .with_context(|| format!("Missing build input: {}", relative.display()))?
        .file_type();
    if kind.is_dir() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            collect_files(root, &relative.join(entry.file_name()), files)?;
        }
    } else if kind.is_file() {
        let name = relative
            .to_str()
            .context("Non-UTF8 build input")?
            .replace('\\', "/");
        files.insert(name, sha256_file(&path)?);
    } else {
        bail!("Unsupported build input: {}", relative.display());
    }
    Ok(())
}
pub(crate) fn source_files(root: &Path) -> Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::new();
    for relative in BUILD_INPUTS {
        collect_files(root, Path::new(relative), &mut files)?;
    }
    Ok(files)
}
pub(crate) fn supported_arch(arch: &str) -> Result<()> {
    if arch != "x86_64" {
        bail!("Unsupported Linux architecture: only x86_64 is supported");
    }
    Ok(())
}
/// What install.sh and manage.sh need; a test compares this with the blocks they load.
const REQUIRED: &[&str] = &[
    "VERSION",
    "scripts/install.sh",
    "scripts/manage.sh",
    "scripts/lib/activate.sh",
    "scripts/lib/apt.sh",
    "scripts/lib/cert.sh",
    "scripts/lib/config.sh",
    "scripts/lib/health.sh",
    "scripts/lib/lab.sh",
    "scripts/lib/mode.sh",
    "scripts/lib/packages.sh",
    "scripts/lib/preflight.sh",
    "scripts/lib/release.sh",
    "scripts/lib/report.sh",
    "scripts/lib/stage.sh",
    "scripts/lib/units.sh",
    "scripts/lib/webstate.sh",
];

/// The files a release carries besides the binaries: VERSION and every script, with their hashes.
/// The names decide where files are written, so anything leaving `scripts/` is refused.
pub(crate) fn release_files(source: &BTreeMap<String, String>) -> Result<Vec<(&str, &str)>> {
    for name in REQUIRED {
        if !source.contains_key(*name) {
            bail!("Release input missing from manifest: {name}");
        }
    }
    let mut files = Vec::new();
    for (name, hash) in source {
        if name != "VERSION" && !name.starts_with("scripts/") {
            continue;
        }
        if name
            .split('/')
            .any(|part| matches!(part, "" | "." | "..") || part.contains('\\'))
        {
            bail!("Unsupported release input: {name}");
        }
        files.push((name.as_str(), hash.as_str()));
    }
    Ok(files)
}

// A source checkout must match every captured build input. A product-only ZIP
// has no source tree, so verify its binary/lock/script set against the same manifest.
pub(crate) fn verify_inputs(
    project: &Path,
    binaries: &Path,
    arch: &str,
) -> Result<serde_json::Value> {
    let manifest: serde_json::Value = serde_json::from_slice(
        &fs::read(binaries.join("manifest.json")).context("Build Linux artifacts first")?,
    )?;
    if manifest["schema_version"].as_u64() != Some(2)
        || manifest["version"].as_str() != Some(rsk_core::VERSION)
        || manifest["arch"].as_str() != Some(arch)
        || !manifest["source_archive_sha256"]
            .as_str()
            .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        || fs::read_to_string(project.join("VERSION"))?.trim() != rsk_core::VERSION
    {
        bail!("Artifact identity mismatch; rebuild Linux artifacts");
    }
    let source: BTreeMap<String, String> = serde_json::from_value(manifest["source_files"].clone())
        .context("Invalid source manifest")?;
    if project.join("Cargo.toml").exists()
        || project.join("Cargo.lock").exists()
        || project.join("crates").exists()
        || project.join("apps").exists()
    {
        if source_files(project)? != source {
            bail!("Source tree changed since Linux build; rebuild first");
        }
    }
    for name in ["rsk-server", "rsk-helper", "Cargo.lock"] {
        let hash = sha256_file(&binaries.join(name))?;
        if manifest["sha256"][name].as_str() != Some(hash.as_str()) {
            bail!("Artifact hash mismatch: {name}");
        }
        if name == "Cargo.lock" && source.get(name) != Some(&hash) {
            bail!("Artifact Cargo.lock differs from source manifest");
        }
    }
    for (name, expected) in release_files(&source)? {
        if sha256_file(&project.join(name))? != expected {
            bail!("Release input changed: {name}");
        }
    }
    Ok(manifest)
}

/// Offline product-packaging check: no SSH or sudo is needed.
pub fn verify_local_release(project: &Path) -> Result<()> {
    verify_inputs(project, &project.join("bin/linux/x86_64"), "x86_64")?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::archive::Scratch;
    use std::path::PathBuf;

    #[test]
    fn only_x86_64_is_supported() {
        assert!(supported_arch("x86_64").is_ok());
        assert!(supported_arch("aarch64").is_err());
        assert!(supported_arch("").is_err());
    }

    /// The blocks the entry points actually load, read from the scripts themselves.
    pub(crate) fn loaded_blocks() -> Vec<String> {
        let entries = [
            include_str!("../../../scripts/install.sh"),
            include_str!("../../../scripts/manage.sh"),
        ];
        let mut names: Vec<_> = entries
            .iter()
            .flat_map(|script| {
                let list = script.split("for block in ").nth(1).expect("block list");
                list.split(';').next().unwrap().split_whitespace()
            })
            .map(|block| format!("scripts/lib/{block}.sh"))
            .collect();
        names.sort();
        names.dedup();
        names
    }

    pub(crate) fn fixture(root: &Path) -> Result<PathBuf> {
        for name in [
            "Cargo.toml",
            "Cargo.lock",
            "crates/test.rs",
            "apps/test.rs",
            "webui/test.html",
            "scripts/install.sh",
            "scripts/manage.sh",
            "scripts/extra/note.sh",
        ]
        .map(String::from)
        .into_iter()
        .chain(loaded_blocks())
        {
            let path = root.join(&name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, &name)?;
        }
        fs::write(root.join("VERSION"), rsk_core::VERSION)?;
        let source = source_files(root)?;
        let output = root.join("bin/linux/x86_64");
        fs::create_dir_all(&output)?;
        fs::copy(root.join("Cargo.lock"), output.join("Cargo.lock"))?;
        let mut hashes = BTreeMap::new();
        for name in ["rsk-server", "rsk-helper", "Cargo.lock"] {
            if name != "Cargo.lock" {
                fs::write(output.join(name), name)?;
            }
            hashes.insert(name, sha256_file(&output.join(name))?);
        }
        fs::write(
            output.join("manifest.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema_version":2, "arch":"x86_64", "version":rsk_core::VERSION,
                "source_archive_sha256":"0".repeat(64), "source_files":source, "sha256":hashes
            }))?,
        )?;
        Ok(output)
    }

    fn hashes(names: &[String]) -> BTreeMap<String, String> {
        names.iter().map(|n| (n.clone(), "h".into())).collect()
    }
    fn complete() -> Vec<String> {
        let mut names = loaded_blocks();
        names.extend(["VERSION", "scripts/install.sh", "scripts/manage.sh"].map(String::from));
        names
    }

    #[test]
    fn a_release_carries_version_and_every_script_and_nothing_outside() {
        let mut all = complete();
        all.extend(["crates/a.rs".to_string()]);
        let source = hashes(&all);
        let names: Vec<_> = release_files(&source)
            .unwrap()
            .into_iter()
            .map(|(name, _)| name.to_string())
            .collect();
        let mut expected = complete();
        expected.sort();
        assert_eq!(names, expected);
        for outside in [
            "scripts/../x",
            "scripts//etc/x",
            "scripts/./x",
            "scripts/..\\x",
        ] {
            let mut bad = complete();
            bad.push(outside.into());
            assert!(release_files(&hashes(&bad)).is_err(), "{outside}");
        }
    }

    #[test]
    fn a_release_lacking_anything_the_entry_points_load_is_refused() {
        for missing in complete() {
            let mut names = complete();
            names.retain(|name| *name != missing);
            assert!(release_files(&hashes(&names)).is_err(), "{missing}");
        }
    }

    #[test]
    fn every_source_directory_is_a_build_input() -> Result<()> {
        let tmp = Scratch::new()?;
        fixture(&tmp.0)?;
        let source = source_files(&tmp.0)?;
        for name in [
            "Cargo.toml",
            "Cargo.lock",
            "VERSION",
            "crates/test.rs",
            "apps/test.rs",
            "webui/test.html",
            "scripts/lib/health.sh",
        ] {
            assert!(source.contains_key(name), "{name}");
        }
        Ok(())
    }

    #[test]
    fn a_changed_source_file_needs_a_rebuild() -> Result<()> {
        for name in ["crates/test.rs", "apps/test.rs", "webui/test.html"] {
            let tmp = Scratch::new()?;
            let output = fixture(&tmp.0)?;
            fs::write(tmp.0.join(name), "changed")?;
            let error = verify_inputs(&tmp.0, &output, "x86_64").unwrap_err();
            assert!(error.to_string().contains("Source tree changed"), "{name}");
        }
        Ok(())
    }

    #[test]
    fn the_artifact_lock_must_be_the_one_in_the_source() -> Result<()> {
        let tmp = Scratch::new()?;
        let output = fixture(&tmp.0)?;
        // A consistent artifact set whose lockfile is not the one that was snapshotted.
        fs::write(output.join("Cargo.lock"), "other dependencies")?;
        let path = output.join("manifest.json");
        let mut manifest: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        manifest["sha256"]["Cargo.lock"] = sha256_file(&output.join("Cargo.lock"))?.into();
        fs::write(&path, serde_json::to_vec(&manifest)?)?;
        let error = verify_inputs(&tmp.0, &output, "x86_64").unwrap_err();
        assert!(error.to_string().contains("differs from source"), "{error}");
        Ok(())
    }

    #[test]
    fn rejects_changed_source_script_or_lock() -> Result<()> {
        let tmp = Scratch::new()?;
        let output = fixture(&tmp.0)?;
        assert!(verify_inputs(&tmp.0, &output, "x86_64").is_ok());
        fs::write(tmp.0.join("scripts/install.sh"), "changed")?;
        assert!(verify_inputs(&tmp.0, &output, "x86_64").is_err());
        fs::write(tmp.0.join("scripts/install.sh"), "scripts/install.sh")?;
        fs::write(output.join("Cargo.lock"), "changed")?;
        assert!(verify_inputs(&tmp.0, &output, "x86_64").is_err());
        fs::remove_file(tmp.0.join("Cargo.lock"))?;
        assert!(source_files(&tmp.0).is_err());
        Ok(())
    }

    #[test]
    fn product_without_sources_still_checks_scripts_and_binaries() -> Result<()> {
        let tmp = Scratch::new()?;
        let output = fixture(&tmp.0)?;
        for name in ["Cargo.toml", "Cargo.lock"] {
            fs::remove_file(tmp.0.join(name))?;
        }
        for name in ["crates", "apps", "webui"] {
            fs::remove_dir_all(tmp.0.join(name))?;
        }
        assert!(verify_inputs(&tmp.0, &output, "x86_64").is_ok());
        fs::write(tmp.0.join("scripts/manage.sh"), "changed")?;
        assert!(verify_inputs(&tmp.0, &output, "x86_64").is_err());
        fs::write(tmp.0.join("scripts/manage.sh"), "scripts/manage.sh")?;
        fs::write(tmp.0.join("scripts/lib/health.sh"), "changed")?;
        assert!(verify_inputs(&tmp.0, &output, "x86_64").is_err());
        fs::write(tmp.0.join("scripts/lib/health.sh"), "scripts/lib/health.sh")?;
        fs::write(output.join("rsk-helper"), "changed")?;
        assert!(verify_inputs(&tmp.0, &output, "x86_64").is_err());
        Ok(())
    }
}
