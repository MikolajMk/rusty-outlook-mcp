# Outlook MCP 0.15.1 verification

## Regression

Outlook can add a separate text node containing “selected” to the active tree item. The previous inspector concatenated this accessibility marker with the painted folder name. The resulting label no longer identified the built-in folder, and the custom path changed immediately after the authorized click.

The fix handles the marker on selected tree items only. An unselected row or a literal name containing “selected” is preserved. Keyless destinations still require the same nodes, unambiguous path, valid ancestors and selected state.

## Test cases

Run `scripts/check 2` on macOS with Chrome. The new cases in [folders.rs](../src/browser/tests/folders.rs) exercise a selected Inbox with no built-in URL, unread badges, localized markers, a conflicting accessible label, selection changes on a keyless tree, and navigation to Sent Items and Archive. The routed fixture uses synthetic mail with network access disabled.

A second fixture changes the route and selected folder but leaves the list loading. The navigation result must indicate `list_pending`. A subsequent list must refuse until rows or a recognized empty-folder marker appear. A message preview cannot supply that marker.

The MCP error keeps `navigation_unconfirmed` and can include a fixed reason. No actual path, account name or browser identifier is returned in a diagnostic.
