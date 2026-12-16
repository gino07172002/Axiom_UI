# Axiom UI 1.0-pre — Engineering Handoff

Start with `SPECIFICATION.md` (Traditional Chinese). `CONFORMANCE.csv` is a traceable acceptance matrix, not a report of native implementation completion. All native statuses are Pending. The five research prototypes are evidence and fixture sources, not an integrated production engine.

## Package contents

- `SPECIFICATION.md`: background, design rationale, ADR, proposed grammar/IR, runtime semantics, control/skin, rendering, migration, milestone and acceptance contract.
- `CONFORMANCE.csv`: requirement IDs, priority, reference evidence, explicit expected outcome and native status. Use it as the project test backlog; append native commands/results/SHA as work proceeds.
- `final_lab/`: last experiment (v0.5) source, declarative skins, standalone HTML, tests and actual screenshot. No Rust implementation.
- `research/AUL_v01_lab.zip` ... `AUL_v04_lab.zip`: unmodified archives of earlier research, with their own READMEs and results. Extract separately. Their parsers and runtimes differ.

## Reproduce the last experiment

Node.js 22 and Python 3 are sufficient for the core; Python Playwright + Chromium for screenshot and pixel checks. `browser_test.py` assumes `/usr/bin/chromium`; change that path for another OS. Browser test uses `set_content` because the research environment blocks file-URL navigation. The standalone HTML itself has no external assets or network requirement.

```sh
cd final_lab
python make_skins.py
node test.js
python build.py
python browser_test.py
```

Expected: 12 core checks, 9 browser checks including 5 pixel fixtures; 5 skins each checked at 21 normalized input samples. `gallery.png` is captured after the interaction tests. Open `demo.html` independently to interact with the examples. Canvas reference sRGB compositing is not a native GPU benchmark. Earlier core tests were rerun with each original directory as working directory (v0.2 `node test_core.js`, v0.3 `node test.js`, v0.4 `node test.js && node benchmark_equivalence.js`); all passed. Earlier browser results remain archived historical evidence.

## Project kickoff

1. Add this package to a research/docs location in the Axiom repository (do not make research JS a production dependency).
2. Ask Codex to read the specification and conformance matrix; audit current repository HEAD, produce M0 ADR and dependency plan, then implement M1–M7 incrementally.
3. Port fixtures to Rust and retain native actual outputs. Keep reference and native result status separate. Use only documented schema/IR capabilities, preserve backward compatibility or propose migration explicitly.
4. Do not delete egui until native parity and human visual acceptance. Do not claim completed Qt/CSS/AAA parity from a few screenshots or proxy-token counts.

This handoff does not modify GitHub. It does not contain a native engine or verified GPT tokenizer results. See §14 of the specification for open risks.
