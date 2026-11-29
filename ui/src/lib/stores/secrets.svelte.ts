/** How secrets are kept and whether Chummy is locked, kept in sync with Rust. */
import { commands, events, type SecretsStatus } from "$lib/ipc";

class SecretsStore {
  status = $state<SecretsStatus | null>(null);
  private started = false;

  async init() {
    if (this.started) return;
    this.started = true;
    await events.onSecretsChanged((s) => (this.status = s));
    this.status = await commands.secretsStatus();
  }

  async refresh() {
    this.status = await commands.secretsStatus();
  }
}

export const secrets = new SecretsStore();
