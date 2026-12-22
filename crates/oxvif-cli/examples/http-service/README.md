# Example clients for `oxvif serve`

The programs list the cameras of a running service, print the stream address of
every profile, and follow the events of a camera. They use only the standard
library of their language. The [service guide](../../../../docs/http-service.md)
describes the endpoints and shows how to create a token.

Start the service with simulated cameras:

```sh
oxvif serve --mock cameras.toml --token-file oxvif-token
```

Then run one of the clients:

```sh
python3 python/list_streams.py http://127.0.0.1:8787 oxvif-token
dotnet run --project csharp -- http://127.0.0.1:8787 oxvif-token
```

With the ID of a camera, they print its events until Ctrl+C:

```sh
python3 python/watch_events.py http://127.0.0.1:8787 oxvif-token yard
dotnet run --project csharp -- http://127.0.0.1:8787 oxvif-token yard
```

## In a test suite

`python/mock_service.py` starts the service with simulated cameras, returns them
to a known state, lets requests fail, and shows what a camera received.
`python/test_your_client.py` uses it to test a program that talks ONVIF itself.
Set `OXVIF` to the executable if it is not on the `PATH`:

```sh
python3 -m unittest discover -s python
```
