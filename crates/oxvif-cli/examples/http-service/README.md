# Example clients for `oxvif serve`

Both programs list the cameras of a running service, read the profiles of each
one, and print the stream address of every profile. They use only the standard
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

`python/test_service.py` shows how a test suite starts the service itself. Set
`OXVIF` to the executable if it is not on the `PATH`:

```sh
python3 python/test_service.py
```
