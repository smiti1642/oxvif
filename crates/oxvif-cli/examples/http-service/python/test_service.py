"""Reads simulated cameras through the service.

    python3 test_service.py
"""

import pathlib
import unittest

from mock_service import MockService
from oxvif_client import ServiceError

CAMERAS = pathlib.Path(__file__).parent.parent / "cameras.toml"


class ServiceTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.service = MockService(CAMERAS)
        cls.addClassCleanup(cls.service.stop)

    def test_the_cameras_of_the_manifest_are_offered(self):
        self.assertEqual(
            [device["id"] for device in self.service.devices()], ["front-door", "yard"]
        )
        self.assertEqual(self.service.info("yard")["model"], "Dome 2")

    def test_every_profile_has_a_stream(self):
        profiles = self.service.profiles("yard")
        self.assertGreater(len(profiles), 1)
        for profile in profiles:
            uri = self.service.stream_uri("yard", profile["token"])
            self.assertTrue(uri.startswith("rtsp://"), uri)

    def test_an_unknown_profile_is_an_error_of_the_caller(self):
        with self.assertRaises(ServiceError) as caught:
            self.service.stream_uri("yard", "no-such-profile")
        self.assertEqual(caught.exception.status, 404)
        self.assertEqual(caught.exception.code, "PROFILE_NOT_FOUND")
        self.assertIsNone(caught.exception.reason)

    def test_events_arrive_without_a_gap(self):
        events = self.service.events("front-door")
        for _ in range(3):
            name, data = next(events)
            self.assertEqual(name, "notification")
            self.assertTrue(data["topic"].startswith("tns1:"), data)
        events.close()


if __name__ == "__main__":
    unittest.main()
