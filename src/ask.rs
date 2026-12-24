//! Asks a person at the terminal, over standard error.

use std::io::IsTerminal as _;

use gens_project::{Asking, Choosing, Confirming, Question, Step, Typing};
use inquire::{Confirm, Select, Text};

use crate::Result;

/// Whether someone can be asked: standard input and error are a terminal, not `TERM=dumb`.
pub(crate) fn possible() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal() && !crate::dumb()
}

/// Asks one question, after why the answer before was refused, and goes on with the answer.
pub(crate) fn ask<F>(asking: Asking<F>) -> Result<Step<F>> {
    if let Some(reason) = asking.refused() {
        eprintln!("# {reason}");
    }
    match asking {
        Asking::Choose(choosing) => choose(choosing),
        Asking::Confirm(confirming) => confirm(confirming),
        Asking::Type(typing) => read(typing),
    }
}

fn choose<F>(choosing: Choosing<F>) -> Result<Step<F>> {
    let Question {
        message,
        help,
        optional,
    } = choosing.question();
    let select = Select::new(&message, choosing.options())
        .with_starting_cursor(choosing.start())
        .with_help_message(&help);
    let chosen = if optional {
        select.prompt_skippable()?
    } else {
        Some(select.prompt()?)
    };
    Ok(choosing.chosen(chosen))
}

fn confirm<F>(confirming: Confirming<F>) -> Result<Step<F>> {
    let Question {
        message,
        help,
        optional,
    } = confirming.question();
    let confirm = Confirm::new(&message)
        .with_default(confirming.suggested())
        .with_help_message(&help);
    let answer = if optional {
        confirm.prompt_skippable()?
    } else {
        Some(confirm.prompt()?)
    };
    Ok(confirming.confirmed(answer))
}

fn read<F>(typing: Typing<F>) -> Result<Step<F>> {
    let Question {
        message,
        help,
        optional,
    } = typing.question();
    let text = Text::new(&message)
        .with_initial_value(typing.offered())
        .with_help_message(&help);
    let line = if optional {
        text.prompt_skippable()?
    } else {
        Some(text.prompt()?)
    };
    Ok(typing.typed(line))
}
