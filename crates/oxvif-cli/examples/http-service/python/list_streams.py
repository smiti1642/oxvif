"""Print the stream address of every profile of every camera.

    python3 list_streams.py URL TOKEN_FILE
"""

import pathlib
import sys

from oxvif_client import Client, ServiceError


def main():
    url, token_file = sys.argv[1:]
    client = Client(url, pathlib.Path(token_file).read_text().strip())
    for device in client.devices():
        print(f"{device['id']} ({device['name']})")
        try:
            for profile in client.profiles(device["id"]):
                uri = client.stream_uri(device["id"], profile["token"])
                video = profile.get("video", {})
                size = f"{video.get('width', '?')}x{video.get('height', '?')}"
                print(f"  {profile['token']}: {size} {uri}")
        except ServiceError as error:
            # One camera that fails does not end the list.
            if error.reason == "device_auth_rejected":
                print("  The camera refuses its stored login.")
            elif error.retryable:
                print(f"  Not available now: {error}")
            else:
                print(f"  {error}")


if __name__ == "__main__":
    main()
