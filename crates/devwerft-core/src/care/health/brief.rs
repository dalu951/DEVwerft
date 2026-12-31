//! Der Auftrag an den Agenten.

use std::fmt::Write;

use super::tidy::{MOVE, Target};
use super::{Kind, LONG, Place};

const RULES: &str = "Rules:\n\
- Behaviour must stay exactly the same. This is a small cleanup, not a redesign.\n\
- Do not change, add, delete or rename any test. Do not touch settings, package.json, lockfiles, \
`.devwerft/`, data or documentation. Change source files only.\n\
- Do not silence the type checker or the linter.\n\
- Keep the change small enough to review in a few minutes, and follow the style of the project.\n\
- Do not commit, push or publish. DEVwerft measures the result, runs the tests and discards the \
change if the code did not get simpler.\n\
- If it cannot be done safely, change nothing and say why.";

pub fn order(target: &Target) -> String {
    let mut text = String::from("Clean up one small thing in this project.\n\n");
    match target.kind {
        Kind::Unused => {
            text.push_str(
                "Nothing in the project seems to use the following code. Check each one, also for \
                 dynamic use, and remove what is really unused, with imports nobody needs any more:\n",
            );
            for find in &target.finds {
                let what = find.name.as_deref().unwrap_or("the whole file");
                let _ = writeln!(text, "- `{what}` in {}", shown(&find.places[0]));
            }
        }
        Kind::Double => {
            text.push_str("The same code exists twice:\n");
            for place in target.places() {
                let _ = writeln!(text, "- {}", shown(&place));
            }
            text.push_str(
                "Keep it once, in the place where it fits best, and use it from both. If both \
                 differ around it, pass the difference as a parameter instead of adding branches.\n",
            );
        }
        Kind::Long => {
            let path = &target.finds[0].places[0].path;
            let _ = writeln!(
                text,
                "`{path}` is {} lines of code over the limit of {LONG}. Move one coherent part with \
                 a clear purpose, at least {MOVE} lines and at most 250, into a file of its own next \
                 to it, and import it. Move the code, do not rewrite it. Do not split the rest.",
                target.finds[0].lines
            );
        }
    }
    let _ = write!(
        text,
        "\n{RULES}\n\nAt the end, say in two or three sentences what you changed."
    );
    text
}

fn shown(place: &Place) -> String {
    format!("`{}`, lines {}-{}", place.path, place.from, place.to)
}

pub fn again(problem: &str) -> String {
    format!(
        "DEVwerft checked your cleanup and cannot accept it yet.\n\n{problem}\n\nFix exactly this. \
         If that is not possible, undo your changes.\n\n{RULES}"
    )
}
