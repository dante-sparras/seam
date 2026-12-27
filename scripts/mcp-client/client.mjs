import { createInterface } from 'node:readline';
import { Client } from '@modelcontextprotocol/client';
import { StdioClientTransport } from '@modelcontextprotocol/client/stdio';

const [command, ...args] = process.argv.slice(2);
const client = new Client({ name: 'seam-driver', version: '1.0.0' });
await client.connect(new StdioClientTransport({ command, args, env: process.env, stderr: 'inherit' }));

const answer = async ({ tool, arguments: given, cancelAfter }) => {
  if (!tool) return { tools: (await client.listTools()).tools, instructions: client.getInstructions() };
  const signal = cancelAfter === undefined ? undefined : AbortSignal.timeout(cancelAfter);
  return client.callTool({ name: tool, arguments: given }, { signal });
};

for await (const line of createInterface({ input: process.stdin })) {
  const result = await answer(JSON.parse(line)).catch((error) => ({ failure: String(error) }));
  console.log(JSON.stringify(result));
}
await client.close();
