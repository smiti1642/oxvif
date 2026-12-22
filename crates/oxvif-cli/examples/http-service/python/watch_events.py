"""Print the events of one camera until Ctrl+C.

    python3 watch_events.py URL TOKEN_FILE DEVICE
"""

import pathlib
import sys

from oxvif_client import Client


def values(items):
    return {item.get("name"): item.get("value") for item in items}


def main(url, token_file, device):
    client = Client(url, pathlib.Path(token_file).read_text().strip())
    for name, data in client.events(device):
        if name == "notification":
            print(data["utc_time"], data.get("topic"), values(data["source"]), values(data["data"]))
        elif name == "event_gap":
            print("Events may be missing or repeated:", data["reason"])
        sys.stdout.flush()


if __name__ == "__main__":
    try:
        main(*sys.argv[1:])
    except KeyboardInterrupt:
        pass
