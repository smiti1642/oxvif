"""A small client for `oxvif serve`. Copy it, or generate one from /openapi.json."""

import json
import urllib.error
import urllib.parse
import urllib.request


class ServiceError(Exception):
    """An error answer of the service.

    `reason` tells who has to act, for example "device_auth_rejected". It is None
    when the request itself was wrong. Expect values that are not known yet.
    """

    def __init__(self, status, error):
        super().__init__(f"{status} {error['code']}: {error['message']}")
        self.status = status
        self.code = error["code"]
        self.reason = error.get("reason")
        self.retryable = error["retryable"]


class Client:
    def __init__(self, url, token, timeout=60):
        self._url = url
        self._headers = {"Authorization": f"Bearer {token}"}
        self._timeout = timeout

    def request(self, path, **query):
        """Return the body of an answer."""
        url = self._url + path
        if query:
            url += "?" + urllib.parse.urlencode(query)
        request = urllib.request.Request(url, headers=self._headers)
        try:
            with urllib.request.urlopen(request, timeout=self._timeout) as response:
                return response.read()
        except urllib.error.HTTPError as answer:
            with answer:
                error = json.load(answer)["error"]
            raise ServiceError(answer.code, error) from None

    def data(self, path, **query):
        """Return the `data` of a JSON answer."""
        return json.loads(self.request(path, **query))["data"]

    def devices(self):
        return self.data("/v1/devices")["devices"]

    def info(self, device):
        return self.data(f"/v1/devices/{device}/info")

    def profiles(self, device):
        return self.data(f"/v1/devices/{device}/profiles")["profiles"]

    def stream_uri(self, device, profile):
        return self.data(f"/v1/devices/{device}/stream-uri", profile=profile)["uri"]

    def snapshot(self, device, profile):
        """Return the bytes of an image: JPEG, PNG or BMP."""
        return self.request(f"/v1/devices/{device}/snapshot", profile=profile)
