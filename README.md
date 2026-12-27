# togi

Finds visual defects in a built web UI, such as stray dividers, doubled padding and borders stacked
on elevation. It needs no browser, no screenshots and no baseline images.

Give it a built Storybook or a built app. It runs the JavaScript against a simulated DOM, lays out
every story or route at desktop and phone width, and checks the resulting boxes. Each defect is
reported once, with the source line that causes it.

The name is 研ぎ, the polishing that brings out the flaws in a blade.

## Install

togi needs [Bun](https://bun.sh) on `PATH` to run the page's JavaScript.

Prebuilt binaries for Linux (x64, arm64) and macOS (arm64) are on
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
| `empty-box` | A visible box with nothing in it |
| `text-spill` | Text cut off by, or running out of, its container |
| `broken-wrap` | Words broken into fragments by a column that is too narrow |
| `text-overlap` | Text drawn over other text |
| `row-outlier` | One row whose trailing control is out of line with the rest |
| `page-scroll` | A page that scrolls although its full-height pane already does |

`focus-border`, `nested-border`, `border-stack` and `border-box` enforce a design policy: separate
with elevation or spacing, and never draw focus as a border. If your design uses outlined cards,
select the other rules with `--only`. Removing a focus outline needs a visible replacement, such as
a background change, or keyboard users lose their place.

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

The rules were tuned on these same projects, so expect more false positives on a new one. The other
six rules reported nothing there; they are covered by test fixtures only. How many defects togi
misses has not been measured.

Boxes landed within 2px of Chromium, or within the drift caused by different font metrics, for 92%
to 97% of the elements sampled from each Storybook.

## Limits

- togi sees geometry and computed styles, not taste. Hierarchy, wording and colour harmony still
  need a person.
- JavaScript that positions elements by measuring them, as popovers, virtual lists and charts do,
  receives zeros. Their contents are checked but their position may be wrong.
- Focus checks model keyboard navigation. They match `:focus-visible` as
  `:focus` and enable `data-keyboard-focus` on the root while probing
  controls. Custom keyboard handlers and focus traps do not run.
- Scaling and rotation are ignored. Hover and other pointer states are not visited.
- A build is code: togi executes its JavaScript in Bun with your user's permissions. Requests made
  by the page are refused, but this is not a sandbox. Only check builds you trust.

## Development

```bash
just check          # formatting, lint, embedded runtime and rule fixtures
just bundle         # after editing runtime/snapshot.ts
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the release steps.

Every rule has a fixture in `src/fixtures.rs` with a defect it must report and near misses it must
leave alone. Add the near miss first when you fix a false positive.

`just shots` outlines findings in Chromium so you can judge them, and `just fidelity` compares box
positions. Both need a directory written by `togi check --dump <dir>` and must run in a project that
has Playwright installed. Set `CHROMIUM` to use a specific browser binary.

## License

MIT
