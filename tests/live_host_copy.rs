//! Opt-in integration test using installed files. Only copies under the fresh
//! temporary directory may enter the transaction. No player is launched.
use anyhow::{Context, Result, ensure};
use bluestacks_debloat::{
    backup_cleanup, cloud, discovery,
    engine::{self, HostOptions},
    platform,
    transaction::{self, Target, Value},
};
use std::{fs, os::windows::fs::MetadataExt, path::Path};

fn copy_tree(source: &Path, dest: &Path) -> Result<()> {
    ensure!(
        fs::symlink_metadata(source)?.file_attributes() & 0x400 == 0,
        "Unexpected reparse point"
    );
    fs::create_dir(dest)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let out = dest.join(entry.file_name());
        let meta = fs::symlink_metadata(entry.path())?;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "Unexpected reparse point"
        );
        if meta.is_dir() {
            copy_tree(&entry.path(), &out)?;
        } else {
            ensure!(meta.is_file(), "Unknown file type");
            fs::copy(entry.path(), out)?;
        }
    }
    Ok(())
}

#[test]
#[ignore = "Requires an idle local BlueStacks 5 installation with BlueStacks X and administrator rights"]
fn installed_player_config_and_store_round_trip_on_disposable_copies() -> Result<()> {
    platform::require_admin()?;
    let original = discovery::select(None, None)?;
    discovery::require_stopped(&original)?;
    let store = cloud::cloud_roots(true, false)
        .into_iter()
        .next()
        .context("BlueStacks X not installed")?
        .0;
    let store = platform::absolute(&store)?;
    let temp = tempfile::tempdir()?;
    let base = platform::absolute(temp.path())?;
    let state = base.join("state");
    let mut snapshot = discovery::snapshot(original.clone())?;
    let install = &mut snapshot.installation;
    install.install_dir = base.join("player");
    install.data_dir = base.join("data");
    fs::create_dir(&install.install_dir)?;
    fs::create_dir(&install.data_dir)?;
    fs::copy(original.player(), install.player())?;
    fs::copy(original.conf(), install.conf())?;
    fs::write(install.adb(), [])?;
    let player = install.player();
    let config = install.conf();
    let copy = base.join("BlueStacks X");
    copy_tree(&store, &copy)?;
    let original_tree = transaction::tree_hash(&copy)?;
    let original_config = fs::read(&config)?;
    let original_player = platform::hash(&fs::read(&player)?);
    let names: Vec<_> = snapshot.instances.iter().map(|i| i.name.clone()).collect();
    let mut plan = engine::host_plan_many(&snapshot, &names, &HostOptions::maximum())?;
    // The host planner also discovers real registry entries, shortcuts and
    // Windows hosts. Explicitly exclude those from this filesystem-only test.
    plan.atomic_groups.clear();
    plan.operations.retain_mut(|op| match &mut op.target {
        Target::File { path } => *path == player,
        Target::Config { path, .. } => *path == config,
        Target::Directory { path, stash, .. } if platform::same_path(path, &store) => {
            *path = copy.clone();
            *stash = base
                .join(".BlueStacksDebloat-backups")
                .join(uuid::Uuid::new_v4().to_string())
                .join("BlueStacks X");
            op.label = "Remove disposable Store copy".into();
            true
        }
        _ => false,
    });
    ensure!(
        plan.operations
            .iter()
            .any(|op| matches!(op.target, Target::Directory { .. })),
        "No reviewed Store folder"
    );
    for op in &plan.operations {
        match &op.target {
            Target::Directory { path, stash, .. } => {
                assert!(path.starts_with(&base) && stash.starts_with(&base));
                assert_eq!(op.after, Value::Present(false));
            }
            Target::File { path } | Target::Config { path, .. } => assert!(path.starts_with(&base)),
            _ => panic!("Unexpected target outside disposable folders"),
        }
    }
    let outcome = transaction::apply(plan, &state, |_| {})?;
    ensure!(!outcome.has_issues(), "{}", outcome.summary());
    assert!(!copy.try_exists()?);
    let backup = outcome.backup.context("Expected a recovery point")?;
    backup_cleanup::verify(&state, &backup)?;
    transaction::restore(&backup, &state, |_| {})?;
    assert_eq!(transaction::tree_hash(&copy)?, original_tree);
    assert!(
        fs::read(config)? == original_config,
        "Configuration differs"
    );
    assert_eq!(platform::hash(&fs::read(player)?), original_player);
    backup_cleanup::delete(&state, &backup)?;
    assert!(backup_cleanup::list(&state)?.is_empty());
    assert!(store.is_dir());
    temp.close()?;
    Ok(())
}
