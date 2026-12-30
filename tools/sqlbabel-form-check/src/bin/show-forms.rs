//! `show-forms`: each reader's tree and every writer's SQL, for one JSON question a line.

use sqlbabel_form_check::forms::main::run::run;

fn main() -> std::io::Result<()> {
    run()
}
