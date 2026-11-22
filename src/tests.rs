mod printer;
mod reader;

use crate::Interpreter;

fn read(text: &str) -> String {
    match Interpreter::default().read(text) {
        Ok(forms) => forms.iter().map(ToString::to_string).collect::<Vec<_>>().join(" "),
        Err(error) => error.to_string(),
    }
}
