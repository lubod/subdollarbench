use super::*;
use crate::campaign::rules_version_of;
use crate::config::TaskType;

/// R142 C2: a run carries its own campaign's rules version.
#[test]
fn r142_c2_each_campaign_has_its_own_rules_version() {
    assert_eq!(rules_version_of("os"), RULES_VERSION);
    assert_eq!(rules_version_of("sql"), crate::report::rules::RULES_VERSION);
    // A retired task keeps the old answer.
    assert_eq!(
        rules_version_of("redis"),
        crate::report::rules::RULES_VERSION
    );
    for (task, version) in [
        (TaskType::Os, RULES_VERSION),
        (TaskType::Sql, crate::report::rules::RULES_VERSION),
    ] {
        let stamp = crate::report::rules::fingerprint_for(task);
        assert!(stamp.starts_with(&format!("{version}+")), "{task}: {stamp}");
        assert_eq!(TaskType::from_name(&task.to_string()), Some(task));
    }
}

/// R142 C4: tickets 0-20 of an sdb-os ladder load; ticket 21 does not.
#[test]
fn r142_c4_an_os_campaign_loads() {
    let root = std::env::temp_dir().join(format!("r142-c4-load-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("sdb-os");
    std::fs::create_dir_all(dir.join("stages")).unwrap();
    std::fs::write(dir.join("stages/0.md"), "# Ticket 0\n").unwrap();
    let write = |accept: u32| {
        let spec = serde_json::json!({
            "name": "sdb-os", "version": 1, "task": "os", "title": "t",
            "description": "d", "ladder": "continue",
            "stages": [{"id": 0, "type": "genesis", "title": "Boot", "prompt": "stages/0.md",
                "acceptance": {"os_stages": [accept]}, "budget_usd": 0.2, "max_turns": 200}],
        });
        std::fs::write(dir.join("campaign.json"), spec.to_string()).unwrap();
        crate::campaign::load_campaign_from(&root, "sdb-os")
    };
    assert_eq!(write(0).unwrap().spec.task, "os");
    write(20).unwrap();
    assert!(write(21).is_err(), "ticket 21 was accepted");
    let _ = std::fs::remove_dir_all(&root);
}
