---
title: The canvas
description: Cards, where new ones go, moving and resizing, zoom, groups and workspaces.
---

Every card sits on one canvas you pan and zoom. Cards never move on their own: a card stays where you put it until you move it.

## Kinds of card

- **Terminal**: a real shell, your login shell, started in the card's directory. See [Terminal cards](../terminal/).
- **Editor**: a file with syntax highlighting (17 tree-sitter grammars), multiple cursors, find and replace, and a file tree beside it (`Cmd K`). No LSP, on purpose. See [Editor cards](../editor/).
- **Diff**: `ift diff` opens the changes against git HEAD, the changed files on the left and one file's diff on the right, in a read-only editor. `Cmd B` adds a blame gutter. See [The diff card](../editor/#the-diff-card).
- **Transcript**: `Cmd I` on a card running Claude Code or Pi opens its session beside it as turns, with tool calls folded under each.
- **Page**: a Markdown file rendered (headings, lists, code, links), read-only. It never takes the keyboard: the wheel scrolls it, and while it is focused the arrows, Page Up/Down, Space, Home and End do too; every other key stays the canvas's. A scrollbar at the right edge shows when there is more below. Web links open in the browser, links to other `.md` files open as Pages. The "Start here" card a first launch shows is one.
- **Browser**: the system's own web view (WebKit, the engine of Safari) inside the card. Pages see Safari's user agent. A card keeps its sign-ins and cookies between restarts, apart from every other app. `Cmd L` opens the address bar, and so does `Cmd T` on the new blank tab. `Cmd F` finds in the page, with a count, and `Enter` steps to the next match. `Cmd` + click, `Cmd Shift` + click and middle-click on a link open it in a new tab, middle-click on a tab closes it, and the mouse's back and forward buttons walk the history (Back on a tab a link opened closes it). A page's `window.open` opens a tab, and its `window.close()` closes it. A download is saved in Downloads under its own name, never over a file, and the status bar shows one readout for all downloads in progress, such as "2 downloads, 41%". There is no DevTools card: "Browser: open DevTools" tells you to use Safari's Develop menu. On Windows and Linux a browser card says "Browser cards are not available on this system yet." A link that belongs to another app (`slack://`, `zoommtg:`, `mailto:`, `tel:`, `spotify:`) does not load in the card: the card keeps its page and asks "open … in its app?". Enter opens the app macOS has registered for that scheme, Escape does nothing. It asks every time, also when a page redirects there by itself, as Slack's magic login does.

## Where a new card goes

`Cmd T` puts a new card next to the card you are on, in its cluster: the cards around it that sit one gap from each other. A hole in that cluster is filled first. After that the cluster grows to the right or downward, whichever keeps it closer to a square, so four cards make a 2x2. The new card is one gap from the cluster's cards and never covers another card. With no card focused, the card takes the first free slot of the workspace.

A new card is 16:9 and sized to fill the window at 100%. `cards.shape`, `cards.width` and `cards.height` change that. `cards.gap` is the space between cards, 25 pixels by default (0 to 200). New cards, splits, a grown card, Canvas: tidy and group frames use it; cards already on the canvas keep their places until you move them or tidy. Dragging still snaps to the 25-pixel grid.

Other ways to place one:

- `Cmd Ctrl T` letters every empty slot around the cards; press a letter.
- `Cmd D` / `Cmd Shift D` split the focused card to the right or below. The halves remember each other, so closing one hands its space back.
- Arrow (`Cmd Alt` + arrow) into an empty slot to get a hollow card; `Enter` asks what goes in it.

## Moving and resizing

Drag a card by its top edge or its label. The card stays put while an outline follows the pointer, and the grid's slots for a card of that size show around it: halves for a half, quarters for a quarter. Near a slot the outline snaps to it; anywhere else it goes where you put it. It wears the focus colour where the card fits and the warning colour where it does not. Drop on free space to move, drop on another card to swap the two, `Escape` to cancel. Any other edge resizes. From the keyboard, `Cmd Alt Shift` + arrow swaps the card with its neighbour. To swap two cards that are not neighbours, select them both (`Cmd` + click the second) and press `Cmd Alt Shift S`, or pick Swap the Two Cards in the right-click menu. Each card takes the other's place and size, and `Cmd Z` puts them back.

`Cmd Ctrl Alt` + arrow slides the card that way into the next gap, which closes the space a resize (`Cmd Alt S`) leaves. The card stops one gutter short of the next card in line, or on the next grid slot when nothing is there, and never overlaps. `Cmd Z` undoes it.

`Cmd Alt S` opens the size list. Full, Half, Quarter and Double resize the focused card from its top-left corner, if that space is free. With two or more cards selected, they resize every selected card and place them like the rows below. Three rows at the end act on every selected card (or on the focused card when none is selected). Each of those three is also in the palette and has an id for `ift run`.

- **Resize to window** (`card.size.window`). Each card keeps its width and takes the window's proportions, so a portrait card from a joined host becomes a landscape card.
- **Default size** (`card.size.default`). Each card goes back to `cards.width` by `cards.height`. Without those settings, it takes the window's shape.
- **Custom size…** (`card.size.custom`). A prompt asks for a width and a height in grid squares. A square is 25 pixels, the unit of `cards.width`, so 50 is 1250 pixels. Type `60x90`, `60 x 90`, `60 90` or `60,90`. The prompt starts from the last size you typed, or from the default size. A side under 8 squares wide or 4 squares tall is raised to that minimum, and a notice says so. A side over 400 squares is refused. The notice after a resize gives the size in pixels.

All three place the cards the same way. Each selected card sits one gutter right of the card on its left and one gutter below the card above it. A neighbour is pulled closer or pushed away, and nothing overlaps. Cards you did not select stay where they are. `Cmd Z` undoes the whole change in one step, and the view then fits the selected cards. A maximised card refuses, with a notice: restore it first.

To give several cards the size of one you already have, use two palette commands. They have no default keys.

- **Card: copy size** (`card.size.copy`) remembers the focused card's width and height. The copy lives for the session only: it is not saved and not on the system clipboard.
- **Card: paste size** (`card.size.paste`) gives that size to the focused card, or to every selected card. It is greyed until something has been copied. `Cmd Z` undoes it in one step.

A pasted card is placed like the rows above: it usually keeps its top-left corner, but it can move into the gap beside a left neighbour that became smaller.

`Cmd Ctrl Shift` + arrow pans the canvas that way by 120 screen pixels a press, at any zoom, and a held key repeats. `ui.panStep` changes the step, from 20 to 1000 screen pixels; a smaller number is a slower pan. The focus stays where it is, as with the mouse. The commands are `canvas.pan.left`, `.right`, `.up` and `.down`, for the palette, `ift run` and your own bindings.

`Cmd Ctrl Enter` grows a card into the gap it sits in, up to the default size, from whichever corner fills that gap. It grows an empty slot the same way: arrow onto a free slot (it has the size of the card you came from), press `Cmd Ctrl Enter`, and the card you make there has the new size.

`Cmd Z` and `Cmd Shift Z` undo and redo on the canvas: a move, swap, resize or a closed card. Undo never closes a card you opened. Inside an editor they are the buffer's.

Canvas: tidy, in the palette, packs the cards into a block, row by row in reading order, exactly one gap apart. The block starts on the grid near the cards' own top-left corner. With two or more cards selected, it packs only those and leaves the others where they are; if the block would land on one of them, it moves to the nearest free place. A group or a split pair moves as one block and keeps its inside arrangement (with a selection, only when all of it is selected). `Cmd Z` puts the cards back.

To make a mess to try it on, the palette has "Debug: scatter the cards over the canvas".

## Zoom

- Scrolling is for cards. A plain scroll, a mouse wheel or two fingers on the trackpad goes to the card under the pointer: a terminal's history, an editor, a page. Over empty canvas it does nothing. To pan, drag with `Cmd` held, middle-drag, hold `Cmd Ctrl` and scroll with two fingers (the canvas follows your fingers, in every direction, over any card including a browser card), or use `Cmd Ctrl Shift` + arrow.
- `Cmd` + scroll, or a pinch on the trackpad, zooms around the pointer. The palette has zoom in and out too. (`Cmd =` and `Cmd -` change the terminal font size; see [Terminal cards](../terminal/).)
- `Cmd Alt` + two fingers (or `Cmd Alt` + the wheel) moves the focus like `Cmd Alt` + arrow, one card for each swipe. `Cmd Shift` + two fingers sideways switches to the next or previous workspace, once a swipe. The momentum after you lift your fingers does not keep moving.
- `Cmd 0` actual size, `Cmd 1` fit the focused card, `Cmd 2` fit everything. `"ui.hideLabelWhenFitted": true` in a ui theme leaves the card's label off on the card `Cmd 1` fitted to the window. It also leaves the label off the only card on a workspace, without `Cmd 1`.
- `Cmd 3` fits the selected cards when several are selected. With one card it fits the card's group, or else the block of cards around it (every card within a gutter of the next).
- Double-click a card's frame or label to fit it; double-click empty canvas to fit everything. A terminal card drawn as bars (only when `ui.textAsBars` is on, see below) fits on a double-click anywhere on it.

Cards draw their text at every zoom. On a slow Mac you can turn on `"ui.textAsBars": true`: far out, or with many cards on screen, text is then drawn as bars, one per word, so a full card still reads as full. `ui.minTextPx` (7 by default) is how big a glyph must be, in device pixels, before text replaces bars, and `ui.glyphBudget` is how many terminal cells may be on screen before every card turns to bars. Neither does anything while `ui.textAsBars` is off.

### Zooming in on a card's bottom

`Cmd 1` on a terminal card that is already fitted zooms in to 150% with the card's bottom edge at the bottom of the window, which is where a long agent answer ends. The status bar says "zoomed". `ui.cardZoom` sets the zoom (1.1 to 4, and `0` turns the behaviour off, so a second `Cmd 1` does nothing new); the older name `ui.readZoom` still works.

While it is on, `Cmd Up` and `Cmd Down` pan three rows inside the card. Typing and `Enter` still reach the shell and bring the view back to the bottom. `Cmd 1` again or `Cmd 2` leaves it, and so does panning or zooming by hand. The palette has it as "Canvas: zoom in on the focused card's bottom".

### Maximising a card

`Cmd Shift Enter` makes the focused card fill the window, and pressing it again puts the card back. `"ui.hideLabelWhenMaximised": true` leaves the card's label off while it fills the window.

### How a fit frames the cards

When the app opens, and when you join a host, every workspace opens at `Cmd 2`: all its cards in view, with its first card focused unless it has a card it remembers as focused. This happens once per workspace each time the app opens. A workspace you zoom in on keeps that view when you leave it and come back. In a joined window the fit is your window's own, not the host's view.

Every fit (`Cmd 1`, `Cmd 2`, `Cmd 3`, the double-clicks) leaves `"ui.fitPadding"` pixels around what it frames, 48 by default; `0` lets the cards touch the window's edges. A fit never zooms past 100%, so a small card stays its own size in the middle of the window; `"ui.fitMagnify": true` lifts that, and a fit then zooms in until the card fills the window. `Cmd 1` on a card that was split frames the whole slot, both halves together; `"ui.fitSplitSlot": false` makes it fit that card alone, so it fills the window.

Interface size is separate from zoom: `Cmd Shift =` and `Cmd Shift -` make the app's own chrome (labels, title bar, status bar, palette, dialogs) bigger or smaller, never terminal text.

## Moving between cards

- `Cmd Alt` + arrow, or `Cmd Alt J K L`, moves focus to the neighbour.
- `Ctrl Tab` is Cmd+Tab for cards: hold Ctrl, press Tab to step through the cards you worked in, most recent first, release to go there. Cards you only crossed with the arrows are left out unless you stayed. Each row names the card: a folder editor shows the folder and the file open in it, a browser shows the page's title and host, and editors, browsers, diffs, transcripts and pages name their kind on the right. A dot beside the row shows the agent state. `"ui.switcherStateColors": true` also colours the whole row with it.
- `Cmd J` puts a letter on every card; press one to go there and frame it. (`Cmd F` finds text inside the card you are on.)
- The palette lists every card by name.

Several cards can be selected at once, and close, split, fit and group then act on all of them:

- Drag on empty canvas to draw a selection rectangle. Every card it touches is selected, and the card nearest where the drag started gets the focus. `Escape` during the drag puts the previous selection back. A click without a drag deselects.
- `Shift` + drag on empty canvas draws a new terminal card: when you let go, a terminal opens in the rectangle, on the grid and at least the smallest card size. A rectangle over a card makes nothing. `Escape` during the drag cancels it.
- `Cmd` + click a card to add it, or a selected card to take it out. On the one card you are in, `Cmd` + click still opens links.
- `Shift` + click on a card's body, label or frame also adds it or takes it out.
- `Cmd A` selects every card of the workspace ("Focus: select every card" in the palette). In a locked editor or browser card `Cmd A` stays the text's or the page's.
- `Cmd Shift` + arrow extends the selection to the neighbour.
- Dragging any selected card by its frame or label moves the whole selection.
- `Cmd Alt Shift` + arrow moves the whole selection one block that way, as one piece: into free space, or trading places with the cards there. It refuses, with a notice, when that would split a card or land in another group. `Cmd Z` undoes it in one step.

While a dialog, the palette, the address bar or the shortcuts panel is open, it keeps every Cmd and Ctrl shortcut to itself, so text shortcuts work in its field and nothing moves the canvas behind it. Their rows and buttons also take a click, and a click outside closes any of them, as `Escape` does. Anything you can click in them shows a hand pointer and lights its row.

## Groups and workspaces

A group is a named frame around a set of cards: `Cmd G` groups the focused card, `Cmd Shift G` dissolves its group, `Cmd [` and `Cmd ]` step between groups.

A workspace is a separate canvas with a tab in the title bar. `Cmd Shift N` makes one, `Ctrl 1` to `Ctrl 9` jump to one, `Cmd Shift [` and `Cmd Shift ]` step. Each tab wears one dot per card, in the cards' reading order, lit in the card's state colour, so you can see from another workspace that something there wants you.

Drag a tab onto another tab to put it in that place: a vertical line shows where it will land, at the left edge of the tab you are over when you drag left and at its right edge when you drag right. Dragging a tab does not move the window. Double-click a tab's name to rename the workspace. Ctrl+Cmd+drag, the system's way to move a window by its body, no longer moves the main window. From the keyboard, "Workspace: move this tab left" and "move this tab right" in the palette do the same. The order is saved, and `Ctrl 1` to `Ctrl 9` follow it.

With `"ui.workspaceIsolation": true`, `Ctrl Tab` walks only the current workspace's cards and the status bar counts only them; the palette still lists every card, so it stays the way across.

"Card: move to workspace…" in the palette sends the focused card, or the selection, to another workspace or a new one. The card takes a free slot there and you stay where you are. "Group: move to workspace…" does the same for the focused card's whole group, with its frame, its name and its cards in the same arrangement and sizes. It lands in the first free block of the other workspace. You can also drag a card by its label or frame, a selection, or a group by its name tab, onto the other workspace's tab: the tab lights up and the drop does the same move. Escape cancels; a drop on your own workspace's tab is an ordinary drop on the canvas.

A workspace can be saved under a name and opened again later. "Workspace: save as…" in the palette keeps the workspace you are on: its cards where they are, each terminal's folder, each editor's open files, each browser's page, and its groups. "Workspace: open saved…" lists what you saved and opens the one you pick as a new workspace, with a fresh shell in each terminal's folder. Saving under a name you already used asks before it replaces that one, and opening the same one twice gives two workspaces. "Workspace: delete saved…" lists them and asks before it deletes the one you pick. A script can do the same: see `ift workspace` in [ift and sessions](../ift-and-sessions/#workspaces-and-cards-from-a-script).

## Card labels and numbers

Every card has a label in its corner: the name you gave it (`Cmd Shift R`), else the running process, else the directory. It also wears a number, `#7`, the lowest one free. `ift attach 7` reaches that card's shell from any terminal.

The label sits top right by default. `"ui.cardLabelPosition"` moves it to `"top left"`, `"bottom left"` or `"bottom right"` (the words in either order); a card in an ssh session shows its ssh badge at the other end of the same edge.

### Opening a local file in the address bar

`Cmd L` takes a path as well as a web address. A line that names a file or folder that exists on this Mac, such as `/Users/me/site/index.html`, `~/site/index.html` or, with a terminal card focused, `index.html`, opens as a `file://` address. The first row says "Open file" and shows the path. A name that is not there behaves as before: a search, or a web address if it looks like one. A relative name is read from the focused terminal card's folder.

### The browser card's right-click menu

A right-click on a browser card's page or on its tab strip opens one menu. Back and Forward are greyed when there is nowhere to go. Reload, New Tab, Close Tab, Reopen Closed Tab, Copy Address and Open in System Browser are always there. Click on a link and the link rows come first: Open Link in New Tab, in New Card, Copy Link Address and Open Link in System Browser. Click in a text field and Cut, Copy and Paste come first. With selected text, Copy does.

### Locking a browser card

A page needs the keyboard for itself, so a browser card works like a locked editor. Click into the page, or press `Enter` on a card you arrived at with the arrows, and the keyboard is the page's: the ring turns the warning colour and the status bar says so. The usual browser chords work then (`Cmd T`, `Cmd W`, `Cmd 1` to `Cmd 9` for tabs). Press `Escape` twice within 400 ms to let go; a single `Escape` goes to the page, which uses it. `Cmd Escape` lets go at once. `Cmd Shift P` opens the command palette from a locked page too.

## The right-click menu

Right-click opens the native macOS menu, with each command's shortcut at the right edge and the rows that cannot run now greyed. What it holds depends on where you click:

- **A terminal**: Copy, Paste, Find…, Search the Web for Selection, Clear Buffer and Show Transcript, then the card rows below.
- **An editor**: Save, Find…, Go to Line…, Transform (every text transform), Show File Tree and Blame, then the card rows below.
- **A card's frame or label**: the card rows below. A click on a terminal's or an editor's frame or label opens the same menu as a click in its text.
- **Bare canvas**: New, Select All Cards, Undo Layout, Redo Layout, Reopen Closed Card, Fit All Cards, Actual Size, Tidy into a Block, Command Palette…, Settings and Keyboard Shortcuts.
- **A workspace tab** (the click does not switch to it): Rename…, New Workspace, Move Left, Move Right and Close Workspace.
- **A file or folder in an editor's tree**: the row lights up while the menu is open. Open, Reveal in Finder, Copy Path and Copy Relative Path.
- **A tab of an editor or browser card**: switches to that tab, then New Tab, Close Tab and Reopen Closed Tab. An editor tab also has Reveal in Finder, Copy Path and Copy Relative Path for its file. A browser tab also has Reload, Copy Address and Open in System Browser.
- **A browser page**: Back and Forward when there is somewhere to go, Reload, Cut, Copy and Paste where they apply, and Open Page in System Browser. On a link: Copy Link Address, Open Link in New Tab, Open Link in New Card and Open Link in System Browser.

The card rows end the menu of a terminal, an editor and a card's frame or label, in this order: Split Right, Split Down, New, Group…, Size, Move to Workspace…, Canvas (Fit Card, Fit Selection, Fit All Cards, Actual Size, Tidy into a Block, Select All Cards), Rename…, Protect, Mask (terminals only), Clear State Colour and Close.

With several terminal cards selected, what you type or paste goes to all of them, and the status bar says how many. Up arrow brings back the last command of each shell, which may not be the same one. Copy and cut act on the focused card alone. When the focused card is an editor, a page or a browser, nothing goes to the terminals.

With several cards selected, a right-click on one of them keeps the selection and opens a menu for all of them: Group, Protect, Clear State Colour, Fit Selection, Move to Workspace… and Close. Rename, Split and Size are left out, since they are for one card. A right-click on a card outside the selection selects that card alone.

A terminal program that uses the mouse, such as vim, tmux or htop, still gets the plain right-click. Hold `Shift` to open the menu over it.

A label that ends in an ellipsis, in the menu and in the command palette, asks you for something more before it acts: a name, a file, an address. One without it acts at once.

The palette, the shortcuts panel and the settings completion treat British and American spellings as one: typing `color` finds "colour", and `maximize` finds "maximise". `ift license` runs `ift licence`.

## Closing and protecting

A card closes when its shell exits, so `exit` or Ctrl+D does what `Cmd W` does. `Cmd Shift T` reopens the last card you closed, where it was, as in a browser. `Cmd W` with more than one card selected asks "close N cards?" first, because `Cmd A` with the keyboard not in an editor selects every card of the workspace.

Closing a terminal card does not kill its program on the spot: a build or an agent mid-turn runs to its end, and `Cmd Shift T` or `Cmd Z` brings the card back with it still live. See [Terminal cards](../terminal/#closing-a-card).

`Cmd Shift L` protects a card: `Cmd W` refuses it, its workspace will not close around it, and if its shell exits a fresh one takes over.

`Cmd Shift H` masks a card while somebody reads your screen: a decoy (by default `log stream`) runs over it at the same size, and nothing you type reaches the card underneath. `Enter` or `Escape` lifts it.
