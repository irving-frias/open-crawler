export type MobileLayer = 'navigation' | 'projects' | 'detail';
export type MobileBackAction = MobileLayer | 'back' | 'programmatic';

const STATE_KEY = 'openCrawlerMobileLayer';

type HistoryPort = Pick<History, 'state' | 'pushState' | 'back'>;

/** Keeps Android's hardware back in sync with transient UI layers. */
export class MobileHistoryController {
  private layer: MobileLayer | null = null;
  private ignoreNextPop = false;

  constructor(private history: HistoryPort) {}

  open(layer: MobileLayer) {
    if (this.layer === layer) return;
    this.layer = layer;
    this.history.pushState({ ...(this.history.state ?? {}), [STATE_KEY]: layer }, '');
  }

  close(layer: MobileLayer) {
    if (this.layer !== layer) return;
    this.layer = null;
    if (this.history.state?.[STATE_KEY] !== layer) return;
    // A queued hardware back must not be mistaken for this programmatic one.
    if (this.ignoreNextPop) return;
    this.ignoreNextPop = true;
    this.history.back();
  }

  handlePop(): MobileBackAction {
    if (this.ignoreNextPop) {
      this.ignoreNextPop = false;
      return 'programmatic';
    }
    const closed = this.layer;
    this.layer = null;
    return closed ?? 'back';
  }
}
