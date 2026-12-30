/** Client for `gtr web`, which listens on this PC only. */
export class GtrError extends Error {
  constructor(readonly code: string, message: string) {
    super(message);
    this.name = "GtrError";
  }
}

export class Gtr {
  constructor(private readonly base = "http://127.0.0.1:8199") {}

  /** Which tools are installed, one line each. */
  async doctor(): Promise<string[]> {
    return (await this.call<{ items: string[] }>("Doctor", {})).items;
  }

  /** Runs a media command, e.g. `["edit", "a.png", "b.png", "gray"]`. */
  async run(args: string[]): Promise<string> {
    return (await this.call<{ message: string }>("Run", { args })).message;
  }

  private async call<T>(method: string, body: object): Promise<T> {
    const res = await fetch(`${this.base}/open_gtr.Gtr/${method}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
    const json = await res.json();
    if (!res.ok) throw new GtrError(json.code, json.message);
    return json as T;
  }
}
