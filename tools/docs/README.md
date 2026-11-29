# `tools/docs` — Local MkDocs Preview and Validation

Self-contained helper scripts for previewing and validating the `docs/`
documentation site locally before pushing changes. Current published docs track
FathomDB **`0.8.32`** (Schema `39`).

## Quick start

```bash
bash tools/docs/serve.sh
# -> http://127.0.0.1:8000 with live reload
```

The first run creates `tools/docs/.venv/` (gitignored) and installs the pinned
`mkdocs` version (`1.6.1`). Subsequent runs reuse that environment. Edit any
file under `docs/` and the browser reloads automatically.

## Scripts

| Script | Purpose |
| --- | --- |
| `serve.sh` | Live-reload preview at `http://127.0.0.1:8000`. Accepts `mkdocs serve` flags (for example `--port 8080` or `--bind 0.0.0.0:8000`). |
| `build.sh` | Strict static build (`mkdocs build --strict`). Output lands in `site/` (gitignored). Matches the CI docs build gate. |

## Directory layout

```text
tools/docs/
├── .gitignore          # ignores .venv/ and __pycache__/
├── README.md           # this file
├── requirements.txt    # pinned mkdocs==1.6.1
├── serve.sh            # bootstrap venv + mkdocs serve
└── build.sh            # bootstrap venv + mkdocs build --strict
```

Never commit `tools/docs/.venv/` or `site/`.

## Validating docs changes

Before committing changes under `docs/`, run the repo's scoped docs validators
from the checkout root:

```bash
./scripts/agent-lint-docs.sh
python3 scripts/check-public-doc-truth.py
python3 scripts/generate-public-docs.py --check
bash tools/docs/build.sh
```

## Troubleshooting

- **`python3` not found:** install Python `3.11+` (`apt install python3 python3-venv` on Debian/Ubuntu, `brew install python` on macOS).
- **`mkdocs build --strict` fails:** fix broken relative links, missing nav entries in `mkdocs.yml`, or invalid Markdown reported by `bash tools/docs/build.sh`.
- **Port already in use:** pass `--port 8080` (or another free port) to `serve.sh`.
- **LAN preview:** pass `--bind 0.0.0.0:8000` to `serve.sh`.
