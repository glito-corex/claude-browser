"""Regenere .github/workflows/build-browser.yml (les etapes sont identiques)."""
from pathlib import Path

# Version amont dont la compilation a reussi sur les runners gratuits
# (tag 159.0.8154.112-1.1). Mettre a jour ces deux valeurs ensemble.
UPSTREAM = 'ungoogled-software/ungoogled-chromium-windows'
UPSTREAM_SHA = '605b889833622c8886334b148c7719ddaef1b856'
STAGES = 16

HEADER = f"""# Fichier genere par brand/generate_workflow.py : ne pas modifier a la main.
# Compile Chromium depuis ses sources en {STAGES} etapes enchainees (limite de 6 h
# par job). Recette : https://github.com/{UPSTREAM} (BSD-3-Clause).
name: build-browser
on:
  workflow_dispatch:

permissions:
  contents: read

concurrency:
  group: build-browser
  cancel-in-progress: false

jobs:
"""


def stage(number):
    needs = f'    needs: build-{number - 1}\n' if number > 1 else ''
    finished = '${{ join(needs.*.outputs.finished) }}' if number > 1 else 'false'
    return f"""  build-{number}:
{needs}    runs-on: windows-2022
    timeout-minutes: 360
    steps:
      - uses: actions/checkout@v7
        with:
          repository: {UPSTREAM}
          ref: {UPSTREAM_SHA}
          submodules: recursive
      - uses: actions/checkout@v7
        with:
          path: claude
      - name: Brancher l'identite Claude Browser
        run: python claude/brand/apply.py hook .
      - uses: ./.github/actions/prepare
      - name: Installer Pillow
        run: python -m pip install pillow==12.0.0
      - id: stage
        uses: ./.github/actions/stage
        with:
          finished: {finished}
          from_artifact: {'true' if number > 1 else 'false'}
    outputs:
      finished: ${{{{ steps.stage.outputs.finished }}}}
"""


PACKAGE = f"""  package:
    needs: build-{STAGES}
    if: needs.build-{STAGES}.outputs.finished == 'true'
    runs-on: windows-2025
    steps:
      - uses: actions/checkout@v7
      - uses: actions/download-artifact@v7
        with:
          name: chromium
          path: chromium
      - name: Assembler et tester avec le navigateur compile
        shell: pwsh
        run: ./scripts/package.ps1 -InputDir chromium -OutputDir dist
      - uses: actions/upload-artifact@v6
        with:
          name: claude-browser-windows-x64
          path: dist
          retention-days: 30
  incomplete:
    needs: build-{STAGES}
    if: needs.build-{STAGES}.outputs.finished != 'true'
    runs-on: ubuntu-latest
    steps:
      - run: |
          echo "Compilation inachevee apres {STAGES} etapes."
          exit 1
"""

if __name__ == '__main__':
    target = Path(__file__).resolve().parent.parent / '.github/workflows/build-browser.yml'
    text = HEADER + ''.join(stage(n) for n in range(1, STAGES + 1)) + PACKAGE
    target.write_text(text, encoding='utf-8', newline='\n')
    print(target)
