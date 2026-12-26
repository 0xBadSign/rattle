// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! Looks for values at which a refused goal fails, in another run of antt that sees through more definitions.
//!
//! That run decides nothing. It starts once the check has failed, its result can only replace the words of an
//! error, and it writes no files that a later check could take.

use std::collections::BTreeSet;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use antt_elab::session::CheckOptions;
use antt_terms::StackBudget;

use crate::check::Attempt;
use crate::check::Leaves;
use crate::check::Libraries;
use crate::check::options;
use crate::handles::Handles;
use crate::interface::Interface;
use crate::library::Library;
use crate::project::Project;
use crate::report::Error;

/// Whether a definition of a module that asks for values was refused with none.
pub(super) fn may_be_found(errors: &[Error], handles: &Handles, libraries: &Libraries) -> bool {
    let refused = without_values(errors);
    let all = libraries.0.iter().flatten().filter(|it| it.may_look_for_values());
    let mut modules = all.flat_map(|it| it.generated().into_values());
    modules.any(|module| {
        let mut own = module.definitions.iter().map(|it| handles.location_id(it.location_id));
        module.may_look_for_values() && own.any(|it| refused.contains(&it))
    })
}

/// Replaces the errors for which it finds values. Whatever else comes of the run is dropped, a failure too.
pub(super) fn find(
    errors: &mut [Error],
    mut project: Project,
    interfaces: impl Iterator<Item = Arc<Interface>>,
    cache: PathBuf,
    threads: usize,
    stack: StackBudget,
) {
    let refused = without_values(errors);
    let Some(last) = project.libraries.iter().rposition(Library::may_look_for_values) else {
        return;
    };
    // An interface of lower steps is only for a check that gives its records or writes one itself. If the first
    // did, this one offers its own goals in one, which stays in memory and is dropped.
    let writes_one = matches!(Leaves::of(&project), Leaves::Interface(_));
    let looking = project.libraries.iter().filter(|it| writes_one && it.may_look_for_values());
    project.exports = looking.map(|it| it.name.clone()).collect();

    project.libraries.truncate(last + 1);
    for library in project.libraries.iter_mut().filter(|it| it.may_look_for_values()) {
        library.look_for_values(|number| refused.contains(&project.handles.location_id(number)));
    }
    project.whole.clear();
    project.computed.clear();
    let options = CheckOptions {
        keeps_files: |_| false,
        keeps_records: |_, _| false,
        ..options(&project, interfaces, &Leaves::of(&project), cache, threads, stack)
    };
    let Ok(attempt) = Attempt::new(&mut project, options) else {
        return;
    };
    if attempt.has_fault() {
        return;
    }

    // Definitions may share a location, but no handle.
    let found = attempt.errors(&project).into_iter().filter(Error::has_values);
    let mut found = HashMap::<_, _>::from_iter(found.map(|it| (it.handle(), it)));
    for error in errors.iter_mut().filter(|it| is_without_values(it)) {
        if let Some(it) = found.remove(&error.handle()) {
            *error = it;
        }
    }
}

fn without_values(errors: &[Error]) -> BTreeSet<u32> {
    errors.iter().filter(|it| is_without_values(it)).map(Error::location_id).collect()
}

/// One for an item that is missing says what to do about that.
fn is_without_values(error: &Error) -> bool {
    error.has_location() && !error.is_undefined() && !error.has_values()
}
