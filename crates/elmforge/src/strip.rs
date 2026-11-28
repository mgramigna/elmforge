//! The strip pass: drops the metadata that [`Options`] turns off (ADR 0004).
//!
//! Lowering builds only the Library node and its `using`s so far, so those are all this visits.
//! Signatures appear only on invocations, which none of these nodes are.

use elmforge_elm::Library;

use crate::options::Options;

/// The metadata fields every ELM element carries.
struct Metadata<'a> {
    local_id: &'a mut Option<String>,
    locator: &'a mut Option<String>,
    result_type_name: &'a mut Option<elmforge_elm::QName>,
    result_type_specifier: &'a mut Option<elmforge_elm::TypeSpecifier>,
}

impl Metadata<'_> {
    fn strip(self, options: &Options) {
        if !options.local_ids {
            *self.local_id = None;
        }
        if !options.locators {
            *self.locator = None;
        }
        if !options.result_types {
            *self.result_type_name = None;
            *self.result_type_specifier = None;
        }
    }
}

pub(crate) fn strip(library: &mut Library, options: &Options) {
    Metadata {
        local_id: &mut library.local_id,
        locator: &mut library.locator,
        result_type_name: &mut library.result_type_name,
        result_type_specifier: &mut library.result_type_specifier,
    }
    .strip(options);
    for using in library.usings.iter_mut().flat_map(|usings| &mut usings.def) {
        Metadata {
            local_id: &mut using.local_id,
            locator: &mut using.locator,
            result_type_name: &mut using.result_type_name,
            result_type_specifier: &mut using.result_type_specifier,
        }
        .strip(options);
    }
}
