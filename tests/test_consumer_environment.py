"""Checks for the search path supplied to extracted operations."""

import tempfile
import unittest
from pathlib import Path

from consumer_environment import subject_environment


class ConsumerEnvironment(unittest.TestCase):
    def test_ambient_tools_do_not_reach_the_subject(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            tools = Path(directory)
            (tools / "taskalisk").touch()
            self.assertEqual(subject_environment(tools), {"PATH": str(tools)})
            (tools / "python").touch()
            with self.assertRaisesRegex(ValueError, "isolated"):
                subject_environment(tools)

    def test_missing_executable_evidence_with_and_without_a_filename(self) -> None:
        from consumer_environment import verify_missing_executable

        with tempfile.TemporaryDirectory() as directory:
            viewer = Path(directory) / "missing viewer.exe"
            command = [str(viewer), "explore"]
            unnamed = FileNotFoundError(2, "missing")
            verify_missing_executable(command, viewer, unnamed)
            verify_missing_executable(
                command, viewer, FileNotFoundError(2, "missing", str(viewer))
            )
            with self.assertRaises(AssertionError):
                verify_missing_executable(
                    command, viewer, FileNotFoundError(2, "missing", "other")
                )
            with self.assertRaises(AssertionError):
                verify_missing_executable(["other"], viewer, unnamed)
            viewer.touch()
            with self.assertRaises(AssertionError):
                verify_missing_executable(command, viewer, unnamed)
