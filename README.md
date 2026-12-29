# togi

Finds visual defects in a built web UI, such as stray dividers, doubled padding and borders stacked
on elevation. It needs no browser, no screenshots and no baseline images.

Give it a built Storybook or a built app. It runs the JavaScript against a simulated DOM, lays out
every story or route at desktop and phone width, and checks the resulting boxes. Each defect is
reported once, with the source line that causes it.

The name is 研ぎ, the polishing that brings out the flaws in a blade.

## Install

togi needs [Bun](https://bun.sh) on `PATH` to run the page's JavaScript.

Prebuilt binaries for Linux (x64, arm64) are on
[GitHub Releases](https://github.com/mekugi-harness/togi/releases), with SHA256 checksums. To build
with stable Rust instead:

```bash
cargo install --git https://github.com/mekugi-harness/togi
just install        # from a local checkout
```

## First check

```bash
bunx storybook build -o storybook-static
togi check storybook-static --source src
```

```text
inset-mismatch (1)
  routes/review-page.tsx:432
    content starts 16px further in than its neighbour `article.review-group`
    div.flex.flex-col.gap-2.px-4.py-3 [review--bulk-saving @1280px, seen 2x]

1 finding; 2 states rendered, 0 partly, 0 blank, 0 failed
```

`--source` turns class names into file and line. It also merges findings that come from the same line
and drops those whose markup exists only in a story file, so it can change the count. Without it togi
names the story file instead.

For an app without Storybook, build it and name the routes to render:

```bash
togi check dist --source src --routes /,/settings,/login
```

The network is off, so an app that waits for a backend shows its loading or error screen. Storybook
gives far better coverage, because stories bring their own data.

## Rules

| Rule | Reports |
| --- | --- |
| `focus-border` | Keyboard focus drawn as a border, outline or ring |
| `stray-divider` | A divider above the first item or below the last one, separating nothing |
| `double-divider` | Two lines drawn against each other |
| `nested-border` | A bordered box directly inside another bordered box |
| `border-stack` | A border on a surface that already has a background or shadow |
| `border-box` | A container set apart by a border alone |
| `inset-mismatch` | Content that starts further in than its neighbours |
| `stacked-padding` | Padding added inside an already padded surface |
| `uneven-padding` | Clearly different space above and below one surface's content |
| `empty-box` | Empty rows, frames or named status icons with no paint |
| `text-spill` | Text cut off, spilling out or squeezed to almost no width |
| `box-spill` | Boxes outside the viewport or controls escaping a frame |
| `text-contrast` | Text below 3:1 contrast on a known solid background |
| `unnamed-action` | An icon-only action with no apparent accessible name |
| `peer-size` | Adjacent, similar controls with different font or SVG sizes |
| `crowded-actions` | Overlapping controls or tiny buttons too close together |
| `row-alignment` | A leading icon off-centre beside a single line of text |
| `wrapped-action` | A lone action wrapping below a label that can truncate |
| `broken-wrap` | Words broken into fragments by a column that is too narrow |
| `text-overlap` | Text drawn over other text |
| `row-outlier` | One row whose trailing control is out of line with the rest |
| `page-scroll` | A page that scrolls although its full-height pane already does |

`box-spill` also flags visible forms whose submit button is partly or fully
below a scrolling panel's edge before scrolling. A sticky footer can keep
the action in view.

`focus-border`, `nested-border`, `border-stack` and `border-box` enforce a design policy: separate
with elevation or spacing, and never draw focus as a border. If your design uses outlined cards,
select the other rules with `--only`. Removing a focus outline needs a visible replacement, such as
a background change, or keyboard users lose their place.

For example, a toolbar label with an ellipsis normally passes. If its
neighbours squeeze it down to 0px, not even the ellipsis fits. To look for
this and escaping controls on narrow screens:

```bash
togi check storybook-static --widths 390 --only text-spill,box-spill
```

A scrolling strip may contain wider items. If the strip itself spills off
the page, togi reports the strip instead of every label it carries.

## Accept a finding

Put `togi.toml` in the directory you run togi from, or pass `--config`. Every entry needs a reason:

```toml
[[allow]]
rule = "border-stack"
element = ".swatch"
reason = "Shows a design token; the border keeps dark swatches visible."
```

Accepted findings stay listed below the report. An entry that no longer matches anything is pointed
out so you can remove it.

## Use in CI

The exit status is 0 when nothing is found and 1 when there are findings. It is 2 when togi itself
fails, or finds nothing but could not render a state at all. States that were `partly` rendered or
`blank` do not change the exit status. `--report-only` exits 0 for findings and unrendered states
alike. `--format json` prints the findings and coverage for scripts.

So read the coverage line as well as the findings. `partly` means that a script or a story's scripted
interaction failed or did not finish, and `blank` means that nothing was painted, so nothing was
checked. Story tests that measure the page, for example through `getBoundingClientRect`, often end up
as `partly`: the simulated DOM has no layout while JavaScript runs, so they read zero.

An app is checked once its page has stopped changing for a moment. On a very busy machine a slow page
can be checked too early, so avoid running togi next to other heavy jobs.

## Options

| Option | Use it to |
| --- | --- |
| `--widths 1280,390` | Choose viewport widths |
| `--scheme light` | Check the light theme; the default is dark |
| `--filter settings` | Check only stories whose id contains the text |
| `--only stray-divider,text-spill` | Report only some rules |
| `--workers 2` | Limit snapshots and layout (default: half the CPUs, max 3) |

`togi check --help` lists the rest.

## Accuracy

Measured in December 2026 on 5 Storybooks and 14 app builds, about 2,000 rendered states. Each of
the 166 findings was compared with a Chromium rendering of the same state, using `just shots`. The
builds are private, so these figures cannot be reproduced from this repository:

| | Findings | False | Debatable |
| --- | ---: | ---: | ---: |
| `focus-border` | 19 | 0 | 0 |
| Border rules (3) | 117 | 5 | 8 |
| `stray-divider`, `double-divider` | 12 | 0 | 4 |
| `inset-mismatch` | 10 | 3 | 0 |
| `text-spill`, `text-overlap` | 8 | 0 | 3 |
| Total | 166 | 8 (5%) | 15 (9%) |

That measurement covered the original 15 rules, tuned on the same projects.
Six returned no findings. In that sample, 92% to 97% of boxes per Storybook
landed within 2px of Chromium or within the drift from font metrics.

A separate check of five Storybooks at 390px and 1280px covered 1,600
story and width combinations, including 42 partial and two blank renders.
We checked the 18 grouped findings from ten new or expanded rules against
live stories in Ardia. Seven did not reproduce. After fixing the snapshot
and subgrid checks, togi reported these 11:

| Check | Before | After |
| --- | ---: | ---: |
| `text-spill`: collapsed labels | 6 | 3 |
| `text-spill`: other overflow | 3 | 1 |
| `box-spill` | 3 | 1 |
| `peer-size`, `unnamed-action` | 2 each | 2 each |
| `text-contrast`, `crowded-actions` | 1 each | 1 each |
| `row-alignment`, `wrapped-action`, `broken-wrap`, `empty-box` | 0 | 0 |

These are observations, not an accuracy estimate. For example, two SVG
icons really can have different sizes by design. Neither sample measured
how many defects togi misses.

## Limits

- Check the rendered story before deciding whether to change a layout.
  In particular, wrapping and icon sizes may be intentional.
- The name and contrast rules are heuristics, not an accessibility audit.
  A label reference can exist but point to empty content. Contrast checks
  skip uncertain backgrounds and can miss inline text. Text strokes and
  hidden content that the layout engine ignores can cause false alarms.
- Scripts can read the viewport size, but measurements of individual
  elements return zeros. Canvas text widths are estimates. Check popovers,
  virtual lists and diagrams in the live app, not just the captured HTML.
- Focus checks model keyboard navigation. They match `:focus-visible` as
  `:focus` and enable `data-keyboard-focus` on the root while probing
  controls. Custom keyboard handlers and focus traps do not run.
- Scaling and rotation are ignored. Hover and other pointer states are not visited.
- A build is code: togi executes its JavaScript in Bun with your user's permissions. Requests made
  by the page are refused, but this is not a sandbox. Only check builds you trust.

## Development

```bash
just check          # formatting, lint, embedded runtime and rule fixtures
just bundle         # after changing the snapshot worker or its patches
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the release steps.

Every rule has a fixture in `src/fixtures.rs` with a defect it must report and near misses it must
leave alone. Add the near miss first when you fix a false positive.

`just shots` outlines findings in Chromium so you can judge them, and `just fidelity` compares box
positions. Both need a directory written by `togi check --dump <dir>` and must run in a project that
has Playwright installed. Set `CHROMIUM` to use a specific browser binary.

## License

MIT
