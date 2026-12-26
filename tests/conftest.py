"""Puts src/ on the import path: pytest 6 (Ubuntu 22.04's) ignores `pythonpath` in pyproject."""
import sys
from pathlib import Path

SRC = str(Path(__file__).resolve().parent.parent / "src")
if SRC not in sys.path:
    sys.path.insert(0, SRC)
