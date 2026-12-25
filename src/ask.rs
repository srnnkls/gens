//! Asks a person at the terminal, over standard error.

use std::io::IsTerminal as _;

use gens_project::{Asking, Prompt, Question, Step};
use inquire::{Confirm, Select, Text};

use crate::Result;

/// Whether someone can be asked: standard input and error are a terminal, not `TERM=dumb`.
pub(crate) fn possible() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal() && !crate::dumb()
}

/// Asks one question, after why the answer before was refused, and goes on with the answer.
pub(crate) fn ask<F: Clone>(asking: Asking<F>) -> Result<Step<F>> {
    let Asking {
        refused,
        question,
        prompt,
    } = asking;
    if let Some(reason) = refused {
        eprintln!("# {reason}");
    }
    let Question {
        message,
        help,
        optional,
    } = question;
    Ok(match prompt {
        Prompt::Choose {
            options,
            start,
            next,
        } => {
            let select = Select::new(&message, options)
                .with_starting_cursor(start)
                .with_help_message(&help);
            next.chosen(if optional {
                select.prompt_skippable()?
            } else {
                Some(select.prompt()?)
            })
        }
        Prompt::Confirm { suggested, next } => {
            let confirm = Confirm::new(&message)
                .with_default(suggested)
                .with_help_message(&help);
            next.confirmed(if optional {
                confirm.prompt_skippable()?
            } else {
                Some(confirm.prompt()?)
            })
        }
        Prompt::Type { offered, next } => {
            let text = Text::new(&message)
                .with_initial_value(&offered)
                .with_help_message(&help);
            next.typed(if optional {
                text.prompt_skippable()?
            } else {
                Some(text.prompt()?)
            })
        }
    })
}
