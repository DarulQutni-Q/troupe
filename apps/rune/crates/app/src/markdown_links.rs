//! A press on a link in Markdown outside a chat reply: the document view of a `.md` file
//! (`MarkdownEditor.tsx`'s `openLinkWithConfirm` through `createExternalLinkClickExtension`)
//! and a note's body (`NoteCard.tsx`'s link). React sends the link to the app-wide external
//! link confirm (`requestExternalLinkOpen`); this does the same, so a click asks before it
//! opens and never opens on its own. A `#fragment` stays inside the document and asks nothing.

use std::rc::Rc;

use ui::markdown::{Hooks, LinkTarget, OnLink};

use crate::State;

impl State {
    /// `requestExternalLinkOpen` for a pressed Markdown link. `files` also confirms a link
    /// that names a file (the editor passes every `href` but a fragment to the confirm).
    pub(crate) fn confirm_markdown_link(&mut self, target: LinkTarget, files: bool) {
        match target {
            LinkTarget::Url(url) => self.request_link_open(&url),
            LinkTarget::File(path) if files => self.request_link_open(&path),
            LinkTarget::File(_) => log::info!("[link] a file link in a note is not opened"),
            LinkTarget::Fragment(_) => {}
        }
    }
}

/// The document view's link hook: everything but a fragment asks first.
pub(crate) fn editor_on_link() -> OnLink<State> {
    Rc::new(|s: &mut State, target, _tx| s.confirm_markdown_link(target, true))
}

/// A note's link hook. A bare path in a note's prose is linked too, but React's `NoteCard`
/// only links a written `http`, `https` or `mailto` URL, so any other link asks nothing.
pub(crate) fn bind_note_links(hooks: &mut Hooks<State>) {
    hooks.on_link = Rc::new(|s: &mut State, target, _tx| match target {
        LinkTarget::Url(url) if !note_links_url(&url) => log::info!("[link] a note link that is not http, https or mailto is not opened"),
        target => s.confirm_markdown_link(target, false),
    });
}

/// The schemes `NoteCard` renders as a link.
fn note_links_url(url: &str) -> bool {
    let scheme = url.split_once(':').map(|(scheme, _)| scheme.to_ascii_lowercase());
    matches!(scheme.as_deref(), Some("http" | "https" | "mailto"))
}
