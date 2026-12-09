"""Hook PostToolUse (Edit|Write) : formate avec rustfmt le fichier .rs que Claude vient de modifier."""

import json
import shutil
import subprocess
import sys
from pathlib import Path


def main() -> None:
    path = (json.load(sys.stdin).get("tool_input") or {}).get("file_path", "")
    if not path.endswith(".rs"):
        return
    # rustfmt trouve rust/rustfmt.toml en remontant depuis le fichier. Repli sur ~/.cargo/bin
    # (PATH d'une session lancée avant l'installation de rustup) ; introuvable : rien.
    rustfmt = shutil.which("rustfmt") or str(Path.home() / ".cargo" / "bin" / "rustfmt")
    try:
        # cwd = dossier du fichier : le proxy rustup y trouve rust/rust-toolchain.toml.
        subprocess.run(
            [rustfmt, "--edition", "2024", path], check=False, cwd=Path(path).parent
        )
    except FileNotFoundError:
        pass


if __name__ == "__main__":
    main()
