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
