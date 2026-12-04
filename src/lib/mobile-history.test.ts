import { describe, expect, it } from 'vitest';
import { MobileHistoryController } from './mobile-history.ts';

function historyMock() {
  return {
    state: null as Record<string, unknown> | null,
    pushState(state: Record<string, unknown>) {
      this.state = state;
    },
    back() {},
  };
}

describe('MobileHistoryController', () => {
  it('records layers and closes the current layer on system back', () => {
    const history = historyMock();
    const controller = new MobileHistoryController(history);
    controller.open('navigation');
    expect(history.state?.openCrawlerMobileLayer).toBe('navigation');
    expect(controller.handlePop()).toBe('navigation');
    expect(controller.handlePop()).toBe('back');
  });

  it('does not close another layer after a programmatic history back', () => {
    const controller = new MobileHistoryController(historyMock());
    controller.open('detail');
    controller.close('detail');
    expect(controller.handlePop()).toBe('programmatic');
    expect(controller.handlePop()).toBe('back');
  });

  it('does not trigger another back during a rapid layer switch', () => {
    const history = historyMock();
    let backs = 0;
    history.back = () => backs++;
    const controller = new MobileHistoryController(history);
    controller.open('detail');
    controller.close('detail');
    controller.open('navigation');
    controller.close('navigation');
    expect(backs).toBe(1);
    expect(controller.handlePop()).toBe('programmatic');
    expect(controller.handlePop()).toBe('back');
  });

  it('deduplicates opening and ignores closing inactive layers', () => {
    const history = historyMock();
    const controller = new MobileHistoryController(history);
    let pushes = 0;
    const originalPush = history.pushState.bind(history);
    history.pushState = (state) => {
      pushes++;
      originalPush(state);
    };
    controller.open('projects');
    controller.open('projects');
    controller.close('navigation');
    expect(pushes).toBe(1);
    expect(history.state?.openCrawlerMobileLayer).toBe('projects');
  });
});
