//! A lead the owner approved for design reaches the designer agent through an Outreach notice.
//! The skill is what tells that agent to claim jobs in a loop and to always finish or fail a
//! claimed lead. These tests go through the real writer ([`ensure_nest_at`]), so dropping the
//! section, a command or a rule fails here.

use super::*;

fn section() -> &'static str {
    let skill = COLONY_CLI_SKILL_MD;
    let start = skill
        .find("## Website design")
        .expect("the website design section exists");
    let rest = &skill[start..];
    let end = rest[3..].find("\n## ").map_or(rest.len(), |at| at + 3);
    &rest[..end]
}

#[test]
fn skill_teaches_every_design_and_hosting_command() {
    for command in [
        "colony whatsapp design next",
        "colony whatsapp design ready <number> --canvas",
        "colony whatsapp design failed <number> --reason",
        "colony whatsapp design host-next",
        "colony whatsapp design hosted <number> --site",
        "colony whatsapp design host-failed <number> --reason",
    ] {
        assert!(
            section().contains(command),
            "the skill is missing: {command}"
        );
    }
}

#[test]
fn skill_ties_each_loop_to_its_notice_and_ends_it_on_no_contact() {
    let section = section();
    assert!(section.contains("`design_requested`"));
    assert!(section.contains("`design_host_requested`"));
    assert!(section.contains("until it prints `{\"contact\": null}`"));
    assert!(section.contains("Never leave a claimed lead without one of the two"));
    assert!(section.contains("Approving a design is the owner's, never yours"));
}

#[test]
fn skill_names_no_business() {
    // The section is generic: how to design and host is in the agent's own instructions.
    let section = section().to_lowercase();
    for name in ["signal story", "signalstory"] {
        assert!(!section.contains(name), "the section names {name}");
    }
}

#[test]
fn skill_written_by_the_previous_release_is_regenerated_with_the_design_section() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join(".signal-story");
    ensure_nest_at(&root).unwrap();

    // What the previous release left on disk: the skill without the workflow, at version 29.
    let skill_dir = root.join(CANONICAL_SKILL_DIR);
    fs::write(
        skill_dir.join("SKILL.md"),
        "# old skill with a short design section",
    )
    .unwrap();
    fs::write(skill_dir.join(".skill-version"), "29\n").unwrap();

    ensure_nest_at(&root).unwrap();

    let refreshed = fs::read_to_string(skill_dir.join("SKILL.md")).unwrap();
    assert!(
        refreshed.contains("No site host is set up on this Mac"),
        "changing the section must bump NEST_SKILL_VERSION so existing nests pick it up"
    );
}

#[test]
fn skill_carries_the_whole_design_workflow() {
    let section = section();
    for step in [
        // Self-check before any design.
        "Claude Design is not available on this Mac",
        "scope types",
        // Research and real material only.
        "web search for the business name and city",
        "real photos of this business only",
        "no stock people",
        "never invent prices, awards, reviews, years in business or phone numbers",
        // One fluid home page, no design system, footer line.
        "Use no design system",
        "fluid page",
        "~/.signal-story/site-host.json",
        "Preview by <the company's name>",
        // Hosting.
        "`domain`, `deployCommand`, `footer`",
        "No site host is set up on this Mac",
        "project/canvas.json",
        "The page must work with no JavaScript",
        "<deployCommand> <slug> design-work/<slug>/site",
        "Exit code 3 means that subdomain belongs to another site: try `<slug>-2`",
        "Never change or remove a site the command did not create",
    ] {
        assert!(section.contains(step), "the workflow is missing: {step}");
    }
}

#[test]
fn skill_no_longer_points_at_instructions_the_agent_does_not_have() {
    // The agent has no instructions of its own for this: the section is the workflow.
    assert!(!section().contains("your own instructions"));
}

#[test]
fn skill_section_has_no_em_dash() {
    assert!(!section().contains('\u{2014}'));
}
