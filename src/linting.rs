use ashly::Interpreter;

use crate::{Failure, output, testing};

pub(crate) fn run(interpreter: &mut Interpreter, files: &[(String, String)]) -> Result<String, Failure> {
    interpreter.lint_loads();
    let (mut modules, mut warnings, mut unloaded) = (Vec::new(), Vec::new(), false);
    for (file, text) in files {
        let module = interpreter.module_of(file);
        if !interpreter.is_loaded(&module)
            && let Err(error) = interpreter.load_file(file, text)
        {
            testing::stopped(&error)?;
            output::tell(format!("{error}\n\n").as_bytes());
            unloaded = true;
        }
        warnings.extend(interpreter.warnings());
        if !modules.contains(&module) {
            modules.push(module);
        }
    }
    let mut warned = false;
    for module in &modules {
        for warning in warnings.iter().filter(|warning| warning.module() == module) {
            output::print(format!("{warning}\n").as_bytes());
            warned = true;
        }
    }
    if warned || unloaded { Err(Failure::Exit(1)) } else { Ok(String::new()) }
}
