//! Fails when a drawing command is missing from what MCP offers.
#![allow(clippy::unwrap_used, clippy::panic)]

use flare_edit::{Command, Session, Tool};
use flare_model::Document;
use std::collections::BTreeSet;

/// The names of the commands, read from the enum itself.
fn in_the_code() -> BTreeSet<String> {
    let source = include_str!("../src/commands.rs");
    let body = source.split("pub enum Command {").nth(1).unwrap();
    let body = body.split("\n}").next().unwrap();
    body.lines()
        .filter_map(|line| line.strip_prefix("    "))
        .filter(|line| line.starts_with(|c: char| c.is_ascii_uppercase()))
        .map(|line| {
            let name: String = line
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect();
            name[..1].to_ascii_lowercase() + &name[1..]
        })
        .collect()
}

#[test]
fn every_command_is_described_and_its_example_runs() {
    let text = include_str!("../../../apps/desktop/src/mcp_commands.json");
    let catalog: serde_json::Map<String, serde_json::Value> = serde_json::from_str(text).unwrap();
    let described: BTreeSet<String> = catalog.keys().cloned().collect();
    assert_eq!(
        described,
        in_the_code(),
        "add or remove the command in apps/desktop/src/mcp_commands.json"
    );
    for (name, entry) in &catalog {
        assert!(!entry["about"].as_str().unwrap().is_empty(), "{name}");
        assert_eq!(entry["example"]["cmd"], name.as_str());
        let command: Command = serde_json::from_value(entry["example"].clone())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        // On a drawing with a shape selected, as most commands expect.
        let mut session = Session::new(Document::new(400.0, 300.0));
        session.set_tool(Tool::Rect);
        session.pointer_down((10.0, 10.0).into(), Default::default(), 1.0);
        session.pointer_move((90.0, 70.0).into(), Default::default(), 1.0);
        session.pointer_up((90.0, 70.0).into(), Default::default(), 1.0);
        session.run(command);
    }
}
