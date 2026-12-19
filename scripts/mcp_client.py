"""Use the Python MCP SDK with a live TokTock TUI on a POSIX PTY. All logs are synthetic."""
import argparse
import asyncio
import datetime as dt
from importlib.metadata import version
import json
from pathlib import Path
import subprocess
import tempfile
import pexpect

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

from terminal_check import Console, fixture


async def ask(client, name, **arguments):
    answer = await client.call_tool(name, arguments, read_timeout_seconds=dt.timedelta(seconds=8))
    assert not answer.isError, answer
    content = answer.structuredContent
    assert json.loads(answer.content[0].text) == content
    assert {'as_of_utc', 'timezone', 'period_start_utc', 'period_end_utc', 'last_scan_utc',
            'stale', 'data_quality'} <= content.keys()
    return content


async def check(exe, root):
    env = fixture(root)
    app = Console(exe, root, env)
    def cli(name):
        return json.loads(subprocess.check_output([exe, '--home', root, name], env=env, timeout=10))

    params = StdioServerParameters(command=str(exe), args=['--home', str(root), 'mcp'],
                                   cwd=root, env={'CODEX_HOME': env['CODEX_HOME'],
                                                  'CLAUDE_CONFIG_DIR': env['CLAUDE_CONFIG_DIR']})
    try:
        app.wait('demo-large')
        async with stdio_client(params) as pipes, ClientSession(*pipes) as client:
            init = await client.initialize()
            print('Python MCP', version('mcp'), 'protocol', init.protocolVersion, 'server', init.serverInfo.version)
            listing = await client.list_tools()
            assert {x.name for x in listing.tools} == {'get_usage_summary', 'get_usage_by_model',
                'get_usage_timeseries', 'get_session_usage', 'get_collection_status'}
            assert all(x.annotations.readOnlyHint and not x.annotations.destructiveHint for x in listing.tools)
            one = cli('summary')
            for period in ['today', 'week', 'month']:
                result = await ask(client, 'get_usage_summary', period=period)
                assert result['totals'] == one[period] and result['timezone'] == 'Asia/Tokyo'
            status = await ask(client, 'get_collection_status')
            assert status['collection']['events'] == 36 and not status['stale']
            key = cli('sessions')[0]
            session = await ask(client, 'get_session_usage', session_key=key['session_key'])
            assert session['session'] == key
            models = await ask(client, 'get_usage_by_model', period='week', limit=2)
            assert models['by_model'][-1]['is_other']
            assert sum(r['total'] for r in models['by_model']) == one['week']['total']
            times = await ask(client, 'get_usage_timeseries', **{'from': models['period_start_utc'],
                'to': models['period_end_utc'], 'granularity': 'day'})
            assert len(times['buckets']) == 7 and sum(x['total'] for x in times['buckets']) == one['week']['total']
            assert (await client.call_tool('get_usage_by_model', {'limit':101})).isError
            app.key('1', '概況')
            app.key('4\r\x15UTC\rs', '保存しました')
            fresh = await ask(client, 'get_usage_summary')
            assert fresh['timezone'] == 'UTC' and fresh['totals'] == cli('summary')['today']
            assert 'UTC' in app.wait('UTC')
            app.key('4\033[F\033[A s', '保存しました')
            hidden = await ask(client, 'get_usage_by_model')
            assert hidden['by_model'] == [] and 'demo-' not in json.dumps(hidden)
            assert (await client.call_tool('get_usage_summary', {'model':'demo-fast'})).isError
            path = root / 'cc/projects/demo/live.jsonl'
            row = dict(type='assistant', timestamp=dt.datetime.now(dt.timezone.utc).isoformat(), sessionId='live',
                       message=dict(id='end', model='demo-large', usage=dict(input_tokens=27, output_tokens=3)))
            path.write_text(json.dumps(row) + '\n', encoding='utf-8')
            for _ in range(60):
                report = await ask(client, 'get_collection_status')
                if report['collection']['events'] == 37:
                    break
                await asyncio.sleep(0.1)
            assert report['collection']['events'] == 37
            assert report['collection']['total_tokens'] == status['collection']['total_tokens'] + 30
        async with stdio_client(params) as pipes, ClientSession(*pipes) as client:
            await client.initialize()
            assert (await ask(client, 'get_collection_status'))['collection']['events'] == 37
        app.key('?', 'キー操作')
        print("PASS  all 5 tools, CLI totals, timezone reload, privacy, live append, reconnect, responsive TUI")
    finally:
        if app.child.isalive():
            app.child.sendcontrol('c')
            app.child.expect(pexpect.EOF)
            app.child.close()
            assert app.child.exitstatus == 0


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('exe', type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        asyncio.run(check(args.exe.resolve(), Path(tmp)))
