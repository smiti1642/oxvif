"""Tests a program that talks ONVIF itself against simulated cameras.

    python3 test_your_client.py

`read_model` stands for the program to test. It connects to the camera and not to
the service, which only prepares the camera and shows what arrived there.
"""

import pathlib
import unittest
import urllib.error
import urllib.request

from mock_service import MockService

CAMERAS = pathlib.Path(__file__).parent.parent / "cameras.toml"
ACTION = "http://www.onvif.org/ver10/device/wsdl/GetDeviceInformation"
REQUEST = """<?xml version="1.0" encoding="utf-8"?>
<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope">
  <s:Body><GetDeviceInformation xmlns="http://www.onvif.org/ver10/device/wsdl"/></s:Body>
</s:Envelope>"""


def read_model(camera_url):
    """Return the model name, or None when the camera refuses to tell."""
    content_type = f'application/soap+xml; charset=utf-8; action="{ACTION}"'
    request = urllib.request.Request(
        camera_url, REQUEST.encode(), {"Content-Type": content_type}
    )
    try:
        with urllib.request.urlopen(request, timeout=10) as response:
            answer = response.read().decode()
    except urllib.error.HTTPError as refusal:
        refusal.close()
        return None
    return answer.partition("Model>")[2].partition("<")[0]


class YourClientTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.cameras = MockService(CAMERAS)
        cls.addClassCleanup(cls.cameras.stop)

    def setUp(self):
        self.cameras.reset()
        self.url = self.cameras.device("yard")["target"]

    def test_a_prepared_camera_and_a_failure(self):
        state = self.cameras.state("yard")
        state["info"]["model"] = "Prepared 7"
        self.cameras.set_state("yard", state)
        self.cameras.fail_next("yard", "GetDeviceInformation")

        self.assertIsNone(read_model(self.url))
        self.assertEqual(read_model(self.url), "Prepared 7")
        actions = [request["action"] for request in self.cameras.requests("yard")]
        self.assertEqual(actions, [ACTION, ACTION])

    def test_nothing_is_left_of_another_test(self):
        self.assertEqual(self.cameras.requests("yard"), [])
        self.assertEqual(read_model(self.url), "Dome 2")

    def test_a_digital_input_is_reported(self):
        events = self.cameras.events("yard")
        next(events)
        self.cameras.set_digital_input("yard", "DigitalInput_1", "active")
        for _, data in events:
            if data.get("topic") == "tns1:Device/Trigger/DigitalInput":
                break
        self.assertEqual(data["source"][0]["value"], "DigitalInput_1")
        self.assertEqual(data["data"][0]["value"], "true")
        events.close()


if __name__ == "__main__":
    unittest.main()
