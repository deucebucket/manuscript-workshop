# MCP server for AI agents

`ws-mcp` lets an AI agent or coding assistant that speaks the
[Model Context Protocol](https://modelcontextprotocol.io) read pages and
transcriptions and write notes, findings and counts in your workshop. It is a
stdio MCP server: the agent's client starts it as a child process. It opens no
network listener and never touches the database directly; it forwards each
tool call to the workshop's loopback **agent API**, which is off by default.

Everything an agent writes is authored `agent:<name>` (the token's name), is
versioned, and appears in the history, so it can be told apart from your own
work and reverted.

## Set up

1. Turn on the agent API in your config (`ws paths` shows where it is):

   ```toml
   agent_api = true
   agent_bind = "127.0.0.1:8461"
   ```

2. Make a token for the agent and keep it secret (it is printed once):

   ```sh
   ws agent add my-agent
   ```

3. Build the server: `cargo build --release -p ws-mcp`.

4. Restart `ws serve`, then register the server with your MCP client. The
   server reads two environment variables:

   - `WS_AGENT_TOKEN` (required): the token from step 2.
   - `WS_AGENT_URL` (optional): default `http://127.0.0.1:8461`.

Most clients take a command and an environment, in a JSON file like this
(merge it into the client's own MCP settings; use the absolute path of the
binary on your machine):

```json
{
  "mcpServers": {
    "workshop": {
      "command": "<path-to-checkout>/target/release/ws-mcp",
      "env": {
        "WS_AGENT_URL": "http://127.0.0.1:8461",
        "WS_AGENT_TOKEN": "replace-with-your-token"
      }
    }
  }
}
```

Clients with a command line usually offer an equivalent, for example
`<client> mcp add workshop -e WS_AGENT_TOKEN=... -- <path>/ws-mcp`. Do not
commit a file that contains a real token.

## Tools

Reading: `list_manuscripts`, `list_pages`, `get_page` (size, original image
path, tiles URL), `list_annotations`, `get_page_counts`, `export_counts`,
`list_findings`, `list_tests`, `get_test`, `get_page_tests`, `get_page_text`
(transcription layers), `get_tag_palette`, `list_symbols`, `list_compositions`,
`list_equations`, `events_since`, and `kb_search` / `kb_get` when a knowledge
base is configured.

Writing: `add_annotation`, `update_annotation`, `put_finding`, `put_tag_palette`,
`put_symbol_set`, `put_symbol`, and `focus` (asks open viewers to fly to a page
or region).

Regions use normalized coordinates (0 to 1) and the page image's sha256, so a
note made on an old version of an image is refused (`409 stale_image`) rather
than misplaced. Errors carry the HTTP status, for example `401` for a bad
token.

## Turning it off

There is no command to delete a single token yet. To cut off every agent at
once, set `agent_api = false` and restart `ws serve`: nothing listens on the
agent port then.
