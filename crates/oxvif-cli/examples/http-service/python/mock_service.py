"""Simulated cameras for tests: starts `oxvif serve --mock` and controls it.

The service runs as a child process on free ports. It uses neither the
registered cameras nor the credential store of the user who runs the tests.
Set OXVIF to the executable if it is not on the PATH.
"""

import json
import os
import pathlib
import secrets
import subprocess
import tempfile

from oxvif_client import Client


class MockService(Client):
    def __init__(self, manifest):
        token = secrets.token_hex()
        with tempfile.TemporaryDirectory() as directory:
            token_file = pathlib.Path(directory, "token")
            token_file.write_text(token)
            command = [os.environ.get("OXVIF", "oxvif"), "serve", "--quiet"]
            command += ["--listen", "127.0.0.1:0", "--mock", manifest]
            command += ["--token-file", token_file]
            self._process = subprocess.Popen(command, stdout=subprocess.PIPE, text=True)
            # The line comes when the service is ready, or never if it failed.
            ready = self._process.stdout.readline()
        super().__init__(json.loads(ready)["url"], token)

    def stop(self):
        self._process.terminate()
        self._process.wait(timeout=20)
        self._process.stdout.close()

    def _control(self, method, path, body=None):
        self._open(f"/v1/mock/{path}", method=method, body=body).close()

    def reset(self):
        """Return all cameras to their state at startup. Call it before each test."""
        self._control("POST", "reset")

    def state(self, device):
        """Return what the camera is made of, to change it and pass it to set_state."""
        return self.data(f"/v1/mock/devices/{device}/state")

    def set_state(self, device, state):
        self._control("PUT", f"devices/{device}/state", state)

    def fail_next(self, device, action, code="s:Receiver", reason="Injected fault"):
        """Let the next request fail whose SOAP action ends with `action`."""
        fault = {"action": action, "code": code, "reason": reason}
        self._control("POST", f"devices/{device}/faults", fault)

    def set_digital_input(self, device, token, state):
        """`state` is "active", "inactive" or "pulse". The camera sends an event."""
        self._control("POST", f"devices/{device}/digital-inputs/{token}", {"state": state})

    def requests(self, device):
        """Return the SOAP requests that the camera received, with masked passwords."""
        return self.data(f"/v1/mock/devices/{device}/requests")["requests"]
