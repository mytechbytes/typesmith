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
