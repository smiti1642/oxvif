"""A small client for `oxvif serve`. Copy it, or generate one from /openapi.json."""

import http.client
import json
import time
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

    def _open(self, path, query=(), headers=(), method="GET", body=None):
        url = self._url + path
        if query:
            url += "?" + urllib.parse.urlencode(query)
        headers = {**self._headers, **dict(headers)}
        if body is not None:
            headers["Content-Type"] = "application/json"
            body = json.dumps(body).encode()
        request = urllib.request.Request(url, body, headers, method=method)
        try:
            return urllib.request.urlopen(request, timeout=self._timeout)
        except urllib.error.HTTPError as answer:
            with answer:
                error = json.load(answer)["error"]
            raise ServiceError(answer.code, error) from None

    def request(self, path, **query):
        """Return the body of an answer."""
        with self._open(path, query) as response:
            return response.read()

    def data(self, path, **query):
        """Return the `data` of a JSON answer."""
        return json.loads(self.request(path, **query))["data"]

    def device(self, device):
        return self.data(f"/v1/devices/{device}")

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

    def events(self, device):
        """Yield (name, data) for each event of a camera, as long as the caller asks.

        "notification" is what the camera reported. After "event_gap", events can be
        missing or repeated, so read again what you derived from earlier ones. Skip
        names that you do not know. A lost connection is replaced and continues where
        it stopped; an error that needs somebody to act is raised.
        """
        last_id = None
        while True:
            headers = {"Last-Event-ID": last_id} if last_id else {}
            try:
                with self._open(f"/v1/devices/{device}/events", headers=headers) as stream:
                    record = {}
                    for line in stream:
                        field, _, value = line.decode().rstrip("\n").partition(": ")
                        record[field] = value
                        if field == "data":
                            last_id = record["id"]
                            yield record["event"], json.loads(value)
            except ServiceError as error:
                if not error.retryable:
                    raise
            except (OSError, http.client.HTTPException):
                pass
            time.sleep(1)
