//! Explicit, reviewable rules, checked through 5.22.297.1001. Unknown settings are
//! never guessed or created. Android packages use a separate exact allowlist.
pub const ADS: &[&str] = &[
    "bst.enable_programmatic_ads",
    "bst.enable_boot_banner",
    "bst.enable_android_ads_test_app",
    "bst.feature.programmatic_ads",
    "bst.feature.enable_boot_promotion_grid",
    "bst.feature.show_gp_ads",
];
pub const STATS: &[&str] = &[
    "bst.feature.android_ads_stats",
    "bst.feature.app_install_stats",
    "bst.feature.send_auto_record_stats",
    "bst.feature.send_internal_notification_stats",
    "bst.feature.send_notification_stats",
    "bst.feature.send_nowbux_login_boot_stats",
    "bst.feature.send_offer_stats",
    "bst.feature.send_programmatic_ads_boot_stats",
    "bst.feature.send_programmatic_ads_click_stats",
    "bst.feature.send_programmatic_ads_fill_stats",
    "bst.feature.send_usage_state_stats",
    "bst.feature.usage_stats",
];
pub const DOWNLOADS: &[&str] = &["bst.enable_smart_downloads", "bst.feature.smart_downloads"];
pub const STORE_STARTUP: &[&str] = &["bst.launch_store_on_boot"];
pub const DISCORD: &[&str] = &["bst.enable_discord_integration"];
pub const DESKTOP_SHORTCUTS: &[&str] = &["bst.create_desktop_shortcuts"];
pub const CLOUD: &[&str] = &[
    "bst.feature.bluestacksX",
    "bst.enable_bsx_app_shortcuts",
    "bst.feature.show_cloud_instance",
    "bst.feature.nowgg_cloud_upload_enabled",
    "bst.feature.auto_upload_nowgg_recording",
    "bst.feature.auto_upload_nowgg_moments",
    "bst.enable_auto_upload_recording",
    "bst.feature.nowgg_login_popup",
    "bst.feature.show_quest_icon",
    "bst.feature.nowbux",
    "bst.show_nowbux_rewards_red_dot_onboarding",
    "bst.feature.show_moments",
    "bst.enable_ai_highlights",
    "bst.feature.show_ai_highlights",
    "bst.ai.enabled",
    "bst.feature.blueai",
    "bst.feature.ai_chat",
    "bst.feature.popout_ai_chat",
    "bst.feature.creator_studio",
    "bst.feature.live_stream",
];

/// A snapshot of the shared switches we can actually read. Desktop options
/// select pending actions, so their checkboxes cannot double as status.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct RuleStatus {
    pub group: String,
    pub enabled: Vec<String>,
    pub disabled: usize,
    pub unrecognized: Vec<String>,
}

pub fn status(config: &crate::config::Config) -> Vec<RuleStatus> {
    [
        ("Store on startup", STORE_STARTUP),
        ("Ads and banners", ADS),
        ("Usage reporting", STATS),
        ("Smart Downloads", DOWNLOADS),
        ("Cloud and rewards", CLOUD),
        ("Discord activity", DISCORD),
        ("New desktop shortcuts", DESKTOP_SHORTCUTS),
    ]
    .into_iter()
    .map(|(group, keys)| {
        let mut status = RuleStatus {
            group: group.into(),
            enabled: vec![],
            disabled: 0,
            unrecognized: vec![],
        };
        for &key in keys {
            match config.get(key) {
                Some("true" | "1") => status.enabled.push(key.into()),
                Some("false" | "0") => status.disabled += 1,
                Some(_) => status.unrecognized.push(key.into()),
                None => {}
            }
        }
        status
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_remote_flags_are_distinct_from_disabled_user_preferences() {
        let config=crate::config::Config::parse("bst.enable_smart_downloads=0\nbst.feature.smart_downloads=true\nbst.launch_store_on_boot=unknown\nbst.feature.show_guest_signin=1\n".into()).unwrap();
        let report = status(&config);
        let downloads = report
            .iter()
            .find(|r| r.group == "Smart Downloads")
            .unwrap();
        assert_eq!(downloads.enabled, ["bst.feature.smart_downloads"]);
        assert_eq!(downloads.disabled, 1);
        assert_eq!(report[0].unrecognized, ["bst.launch_store_on_boot"]);
        assert!(
            report
                .iter()
                .all(|row| !row.enabled.iter().any(|k| k.ends_with("guest_signin")))
        );
        assert_eq!(report.iter().map(|r| r.enabled.len()).sum::<usize>(), 1);
    }
}
