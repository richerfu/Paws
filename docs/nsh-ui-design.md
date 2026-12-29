# Paws UI contract

The pinned NSH Design Guides and Gallery are the reference for Paws. UI code
uses public NSH controls; Core commands, receipts and domain ownership remain
outside presentation. See [the three-layer architecture](nsh-three-layer-architecture.md).

See [profile overrides](network-overrides.md) for the draft, preview, script editor, and engine compatibility contract.

## Foundations

- [Rust theme tokens](../ui/rust/src/ui/tokens.rs) define light and dark colors,
  typography, spacing, radii and motion. Ordinary sections have a flat surface
  and an external heading. Shadows belong to raised controls and overlays.
- The same module selects the Gallery control tier through `is_desktop()`.
  Phone and Pad use touch sizes, even with a keyboard. PC uses pointer sizes.

  | Control | Touch (Phone, Pad) | Pointer (PC) |
  | --- | --- | --- |
  | Button regular / small | 40 / 36, 15 / 13-point label | 28 / 24, 14 / 12-point label |
  | Full-width primary and stop button | 48 | 34 |
  | Icon button | 40, icon 18 | 28, icon 15 |
  | Text field | 46, 15-point text | 32, 14-point text |
  | Select, Picker | 44 | 32 |
  | Segmented control regular / small | 40 / 32 | 30 / 24 |
  | Switch | 44 x 26, knob 22 | 38 x 22, knob 18 |
  | Checkbox, radio | 22 | 16 |
  | Settings control row (least height) | 56 | 40 |
  | Section surface radius | 16 | 10 |
  | Body, row label / note | 15 / 13 | 14 / 12 |
  | Menu row, sheet row | 46, 16-point text | 26, 13-point text |

  Section surfaces have a 1-point edge and no shadow. Badges are 26 points
  tall with 12-point text on both tiers. The compact filter picker matches the
  small segmented control at 32 points on touch devices and 24 on PC.
  Touch `hit_slop` targets 48-point press areas without
  enlarging the painted control. Header titles use 17-point text. Text rows grow
  with font scale. Long values wrap or have a complete details view, and
  comparable numbers use tabular figures.
- Desktop always uses its own workspace: a 232-point scrolling sidebar (9 concise
  noun destinations in one `<Tabs>` list: 4 unheaded primary workspaces, 4 `Network`
  items, and a bottom-pinned `Settings` entry; 28-point rows with 1-point selected
  border and `400`/`500` weight contrast), or a 64-point icon rail (36-point tiles,
  `panel-left` expand toggle) in a narrow window, with tooltips and single-Tab-stop
  arrow-key focus. The brand block is 40 points tall without a divider; the content
  toolbar is 52 points, and the Phone header is 52 points. Root destinations are
  direct switches; Back belongs to nested tasks. Wide-screen `Settings` hosts
  `Network`, `Appearance`, `Backups`, and `About` via top segmented tabs, while
  `Converter` opens from the `Subscriptions` toolbar. The mobile Settings hub and
  duplicate request-history link are absent from the desktop sidebar.
- Overview renders all policy groups directly without truncation or collapse on
  every platform; wide viewports separate the status column (connection hero,
  node summary and speed) and the full policy-group column. Desktop nodes use a
  group browser and member pane. Connections and request history share one
  workspace with count-badged tabs, compact protocol/sort/status filters, Phone
  bottom-sheet details, Pad master-detail, and PC `DataTable` (40-point rows, 32-point header)
  plus a closable inspector. Object commands use anchored menus and right click;
  short forms use Phone bottom sheets or centered Pad/PC dialogs.
- Phone and narrow Pad use bottom navigation for root destinations and native
  Back for details. Pad uses the sidebar from 840 logical points, independent of
  orientation. [Workspace layout](../ui/rust/src/layout.rs) subtracts its 64/232-point sidebar, page cap,
  padding and gutter before admitting 240/320-point collection/detail minima.
  Font growth increases those minima; insufficient space uses two pages.
  Root switches retain each workspace stack, query, object and scroll anchor;
  Back only pops the current workspace. Resize preserves mounted drafts.
  A landscape phone keeps bottom navigation. Desktop controls reserve the
  platform's title-bar insets before choosing text or compact icon actions.

## Controls and surfaces

- Connect and Stop share the same full-width button dimensions. Connecting
  retains the primary color. Disconnecting retains the red `stop` surface
  and white foreground. Busy commands show a label and replace the icon
  in place, keep their contrast and reject repeated presses.
- Interactive table and list rows use native buttons with keyboard focus,
  hover and pressed feedback. Use a visible focus ring on keyboard navigation.
  Keep text at or above the 12-point note size for readable secondary labels.
- Switches in a network form edit that section's draft. Each section has its
  own Save action. Native radio groups apply language and theme immediately.
  Converter and rule options use native checkboxes. State follows the draft,
  including the value announced to assistive technology.
- The subscription list and detail use the same provider quota. Add reported
  upload and download bytes, divide by a positive total and clamp the fill at
  100%. Keep the actual byte count visible, including overages. Show only
  the used bytes when there is no positive quota. NSH `Progress.value` takes
  a number from 0 to 100. Layout `percentage()` takes a fraction from 0 to 1.
- Object menus use sheets on Phone and anchored popups on PC and wide Pad.
  Keep menu state with its owner across refreshes. Close the menu when a
  virtual cell receives a different object. Release its navigation guard
  before dispatching the chosen command.
- Consequential actions use `AlertDialog.show`, name their scope, and label the
  result explicitly. A canceled dialog never submits a command. Async results
  are fenced to the owning route and lifetime.
- Short forms have visible labels, a scrolling body and a fixed footer. Native
  Scroll owns focused-input visibility; dialogs and the retained YAML editor
  also account for the keyboard around their fixed content.
- External destinations use native Link semantics and the existing platform
  command boundary. Copy and other application commands remain buttons.

## Page behavior

| Area | Presentation and interaction |
| --- | --- |
| Home and proxies | Connection focal point with solid red stop action, all policy groups expanded on Home, group/member browsing, stable selection |
| Subscriptions | Search above a virtualized list, current/update/usage metadata, native object menus, Gallery `ChoiceTile` local/QR import + URL form |
| Traffic | Comparable usage figures, distinct upload/download chart series, a true zero baseline, connection and DNS drill-down |
| Connections and requests | Unified workspace with active/history tabs, compact filters, Phone bottom sheet, Pad master-detail, PC `DataTable` + inspector |
| Resources | Compact provider/rule rows, details on demand, explicit ordering and scoped revision-safe commands |
| Logs | Live pause/resume and clear actions, read-only archives, 5-level tabs, `13.5 pt` monospace rows, follow pill, sheet/inspector details |
| Network | Separate VPN, DNS and local service drafts, inline field errors and a collapsible engine preview |
| Converter | Save on departure, mark generated output stale after edits and preserve failed drafts |
| Diagnostics | Separate current state, probe and DoH policy. Explain missing proxy groups. A removed group blocks submission while the domain draft remains editable. |
| Backups | Separate local and WebDAV actions, inline URL validation and specific restoration confirmations |
| Appearance, About and privacy | Native preferences, readable full version/data text and external links |
| YAML editor | Retained native Editor, find/wrap/validate/save, exact drafts and native discard decisions |

The compact Settings hub links to Network, Appearance, Connections, Rules,
Logs, Diagnostics, Backups, Converter and About. The wide workspace keeps
Network, Appearance, Backups and About together. It places the four network
tools in the sidebar and opens Converter from Subscriptions. Check both paths
when changing a shared page. Verify nested navigation through Advanced
Diagnostics and Privacy, and return with system Back or the header back button.

## Motion and keyboard

The [control layer](../ui/rust/src/ui/controls.rs) uses native state feedback.
The switch thumb and track use the 120 ms feedback token, which becomes
zero under reduced motion. Recurrent telemetry and quota changes update values
directly. A connection status update only changes the sidebar footer and
does not remount navigation tabs. Recycled list cells must never replay an
entrance animation.
The [shared spinner](../ui/rust/src/ui/surface.rs) uses the native NSH Spin
keyframes with an 800 ms cycle and a target of 30 frames per second.
Keep the spinner mounted while the same command is pending. Reduced motion
keeps the static indicator, busy label and disabled state. Only mount the
delay for a node latency indicator while the check is in progress.

Native radio groups have one Tab stop and support arrow keys. Sheets and
dialogs keep the action area above the software keyboard. The editor and
secondary forms deduct the bottom safe area already reserved by the workspace.

Desktop shortcuts are Mod+1–8 for Overview, Subscriptions, Proxies, Traffic,
Connections, Rules, Logs and Diagnostics, Mod+, for unified Settings, and
Mod+R for refresh. The active YAML editor owns Mod+S (save), Mod+F (find) and
Mod+Shift+R (reload with its discard guard). Native menus, radio groups and
dialogs own their keyboard traversal, focus and Escape behavior.

## Verification boundary

Acceptance tests exercise actual production views and CoreClient with public
synthetic fixtures. Geometry tests cover narrow and desktop widths, both themes,
long content, sibling containment and end-of-scroll access. Platform-specific
tests set the desktop idiom explicitly; width alone is insufficient.

Headless results do not prove OHOS pixels, IME, frame cadence or real traffic.
The release candidate is installed with transfer hash verification, regressed on
the physical Phone first, and then on the local MateBook PC emulator. Personal
profiles are preserved and never used for synthetic YAML edits or VPN starts.
