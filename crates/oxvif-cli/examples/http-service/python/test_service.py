"""How a test suite uses simulated cameras.

    python3 test_service.py

The service runs as a child process on a free port. It uses neither the
registered cameras nor the credential store of the user who runs the tests.
"""

import json
import os
import pathlib
import secrets
import subprocess
import tempfile
import unittest

from oxvif_client import Client, ServiceError

CAMERAS = pathlib.Path(__file__).parent.parent / "cameras.toml"


class ServiceTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        token = secrets.token_hex()
        with tempfile.TemporaryDirectory() as directory:
            token_file = pathlib.Path(directory, "token")
            token_file.write_text(token)
            command = [os.environ.get("OXVIF", "oxvif"), "serve", "--quiet"]
            command += ["--listen", "127.0.0.1:0", "--mock", CAMERAS]
            command += ["--token-file", token_file]
            cls.service = subprocess.Popen(command, stdout=subprocess.PIPE, text=True)
            # The line comes when the service is ready, or never if it failed.
            ready = cls.service.stdout.readline()
        cls.addClassCleanup(cls.stop)
        cls.client = Client(json.loads(ready)["url"], token)

    @classmethod
    def stop(cls):
        cls.service.terminate()
        cls.service.wait(timeout=20)
        cls.service.stdout.close()

    def test_the_cameras_of_the_manifest_are_offered(self):
        self.assertEqual(
            [device["id"] for device in self.client.devices()], ["front-door", "yard"]
        )
        self.assertEqual(self.client.info("yard")["model"], "Dome 2")

    def test_every_profile_has_a_stream(self):
        profiles = self.client.profiles("yard")
        self.assertGreater(len(profiles), 1)
        for profile in profiles:
            uri = self.client.stream_uri("yard", profile["token"])
            self.assertTrue(uri.startswith("rtsp://"), uri)

    def test_an_unknown_profile_is_an_error_of_the_caller(self):
        with self.assertRaises(ServiceError) as caught:
            self.client.stream_uri("yard", "no-such-profile")
        self.assertEqual(caught.exception.status, 404)
        self.assertEqual(caught.exception.code, "PROFILE_NOT_FOUND")
        self.assertIsNone(caught.exception.reason)

    def test_events_arrive_without_a_gap(self):
        events = self.client.events("front-door")
        for _ in range(3):
            name, data = next(events)
            self.assertEqual(name, "notification")
            self.assertTrue(data["topic"].startswith("tns1:"), data)
        events.close()


if __name__ == "__main__":
    unittest.main()
