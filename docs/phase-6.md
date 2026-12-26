# Phase 6: packages and templates

Delivered in four parts.

1. Packages: ask, download, cache and work offline.
2. A new document from a template.
3. A form for a template's settings.
4. Custom code and advanced Typst elements.

## Part 1

A document may import packages from Typst Universe. When one is not on the
computer, a bar names it and offers to download it, with the packages it needs
in turn. Nothing goes online unasked.

Packages are kept where the Typst command line tool keeps them, so one copy
serves both, and documents lay out without a network afterwards. Packages
installed by hand, such as `@local` ones, are used but never downloaded.

`datetime.today()` now gives the current date, as the command line tool does, so
a document that asks for it changes from day to day.

`invoice-pro` 0.6.0 also uses `loom`, `sepay`, `ibanator` and `rustycure`.
`basic-report` 0.5.0 also uses `hydra` and `oxifmt`. `ibanator` and `rustycure`
are under EUPL-1.2 and the rest under MIT or Apache-2.0. None is shipped with
TypeSmith.

Limits: a package cannot be updated or removed from the app, and a download
cannot be cancelled. A package that builds its import path while running is only
reported by the layout error.

### Checked

Automated tests of finding what is missing, laying out from an installed
package, and, on request (`--ignored`, uses the network), downloading both
templates and laying them out. In the running app: downloading `basic-report`
from the bar, typing in its text, restarting without the bar, and compiling the
saved file with the Typst command line tool.

Not yet tried: `invoice-pro` in the app, a failed download, a computer with no
network and PDF export.

## Part 2

File › From template lists the built-in GST invoice, `invoice-pro` 0.6.0 and
`basic-report` 0.5.0, which stay at the versions tried here. "Browse all
templates" downloads the Typst Universe list (about 3 MB) and searches it; each
result is the newest version this compiler can lay out.

Creating asks for a name and makes a new folder of that name, holding the
document, named after the folder, and the template's files. An existing folder
is never written into. A template not yet on the computer is downloaded with
what it needs. The GST invoice sample is made the same way and replaces its own
menu entry.

Limits: the list is downloaded again each time the app is started, there are no
pictures of templates, and other templates than the two named are untried. A
template that needs its own fonts falls back to others.

### Checked

Automated tests of choosing versions from the list, searching, and making a
folder from a template, and, on request, creating both named templates from the
network and reading the live list. In the running app: opening the dialog,
loading and searching the list, creating `invoice-pro`, typing in an item,
saving, and compiling the file with the command line tool.

Not yet tried in the app: creating `basic-report`, the GST invoice or a browsed
template through the dialog, and a failed download.

## Part 3

When a document is shown with a function from a package, the Properties panel
lists that template's settings, read from the function's definition: those the
document sets first, the rest under "more settings" with the template's own
value shown. Text, numbers, yes or no, and dates can be filled in; emptying a
box goes back to the template's own value. Text inside groups already written,
such as the sender's name, can be edited. Each change is written into the call
and can be undone.

Limits: fonts and the like are typed by name. Colours, themes, images, lists and
new entries in a group are changed in Source view. Only templates from packages
are read, not functions of your own.

### Checked

Automated tests of reading settings through a re-exported function, writing
text, numbers, yes or no, dates and group entries, removing them, and adding one
to each shape of call; on request, the same on `invoice-pro` and `basic-report`.
In the running app on `invoice-pro`: changing the sender's name, filling in an
unused setting, undoing it, saving and compiling with the command line tool.

Not yet tried in the app: `basic-report`, a yes or no setting, picking a date
and a value the template refuses.

## Part 4

A Code panel (View or Window, then Code) lists the document's imports, set and
show rules, variables, functions, and calls of counters, state, queries,
context, metadata and the document's own functions. A simple value, such as a
size in a set rule or a variable's text, is a box; anything can also be edited
as code or removed. Clicking an entry shows it in Source view. New code is
inserted from a short list of examples or a blank one; rules, variables and
imports go on their own line before the caret's paragraph. Code that does not
parse is refused and stays in the box.

Limits: the check is of syntax only, so code that parses but fails is reported
as a problem like any other. Show rules are edited as code. Plain uses of a
variable are not listed. Removing a variable or function does not remove its
uses.

Choosing a package's version and previewing a template (§14) came later, below.

### Checked

Automated tests of what is listed, changing and removing entries, refusing
incomplete code, and that every example goes in and lays out. In the running
app: changing a text size and a variable, inserting the current page number,
refusing incomplete code, removing an entry and saving.

Not yet tried in the app: imports, functions, yes or no and date values, the
blank example, and the panel on a large document.

## Versions and preview

New from template can show the first page a template makes before creating
anything, and lists the other versions of a template from Typst Universe. In the
Code panel, a line that imports a public package offers its other versions; if
the chosen one is not on the computer, the usual bar offers to download it.
Only versions this compiler can lay out are listed.

A preview downloads the template if need be, lays it out in a temporary folder
and removes the folder.

### Checked

Automated tests of the version list, the built-in sample's preview and, on
request, a Universe template's preview and versions. In the app on macOS:
previewing the GST invoice and `basic-report`, and listing the latter's
versions.

