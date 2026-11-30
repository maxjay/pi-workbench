// Settings: the agents wbd found, which one a new conversation starts
// with and whether Claude Code asks before it acts, the two folders the workbench works in, and the other programs it
// works with.

import { createResource, For, type Resource, Show } from 'solid-js';
import { createAction } from '../components/action';
import { count } from '../components/count';
import { ask } from '../daemon';
import type { Agent } from '../protocol/Agent';
import type { Settings } from '../protocol/Settings';
import {
  agentName,
  askOffer,
  defaultAgent,
  knowOffer,
  offerFailed,
  offers,
  setDefaultAgent,
} from '../state/conversations';
import { health } from '../state/health';
import { open } from '../state/tabs';
import { setTheme, type Theme, theme } from '../state/theme';

/** The settings wbd keeps, as last asked, and a way to put a newer answer in. */
interface Kept {
  settings: Resource<Settings>;
  set: (settings: Settings) => void;
}

export function SettingsPage() {
  const version = (agent: Agent) => (agent === 'pi' ? health()?.pi : health()?.claude);
  // Asked once each time Settings is shown, for all of it.
  const [settings, { mutate }] = createResource(
    async () => (await ask({ method: 'settings.get' }, 'settings')) as Settings,
  );
  const kept: Kept = { settings, set: (now) => mutate(now) };
  return (
    <div class="home">
      <section class="section" aria-labelledby="agents">
        <div class="section-head">
          <h2 id="agents">Agents</h2>
        </div>
        <p class="dim">
          A new conversation starts with the default, on the model and effort you last picked for it. You can
          pick the other agent, model or effort for any conversation, where you write.
        </p>
        <div class="rows">
          <For each={['pi', 'claude'] as Agent[]}>
            {(agent) => (
              <div class="row setting-row">
                <span class="table-name">{agentName[agent]}</span>
                <span classList={{ dim: !version(agent) }}>
                  {version(agent) ?? 'not found in WSL'}
                  <Show when={version(agent)}>
                    <SignedIn agent={agent} />
                  </Show>
                </span>
                <Show
                  when={defaultAgent() === agent}
                  fallback={
                    <button
                      type="button"
                      class="button"
                      disabled={!version(agent)}
                      onClick={() => setDefaultAgent(agent)}
                    >
                      Make default
                    </button>
                  }
                >
                  <span class="dim">Default</span>
                </Show>
              </div>
            )}
          </For>
          <ClaudeAsks {...kept} />
        </div>
      </section>

      <Folders {...kept} />

      <Show when={health()}>
        {(h) => (
          <section class="section" aria-labelledby="machine">
            <div class="section-head">
              <h2 id="machine">This machine</h2>
            </div>
            <dl class="facts">
              <dt>wbd</dt>
              <dd>{h().version}</dd>
              <dt>Runs in</dt>
              <dd>{h().distro ?? 'Linux, outside WSL'}</dd>
              <dt>dova</dt>
              <dd classList={{ dim: !h().dova }}>{h().dova ?? 'not found in WSL'}</dd>
              <dt>Log</dt>
              <dd class="setting-theme">
                <span class="dim">What wbd asked and ran, and what failed.</span>
                <button type="button" class="quiet" onClick={() => open('log')}>
                  open
                </button>
              </dd>
              <dt>Theme</dt>
              <dd class="setting-theme">
                {/* System follows Windows. */}
                <For each={['system', 'light', 'dark'] as Theme[]}>
                  {(each) => (
                    <button
                      type="button"
                      class="quiet"
                      aria-pressed={theme() === each}
                      onClick={() => setTheme(each)}
                    >
                      {each}
                    </button>
                  )}
                </For>
              </dd>
            </dl>
          </section>
        )}
      </Show>
    </div>
  );
}

/**
 * The folder your clones are in, and the workbench's own. A pull request or a ticket opens
 * from any clone in the first. A pull request's checkout for the agent is made in the second,
 * and removed when the pull request ends.
 */
function Folders(props: Kept) {
  const settings = props.settings;
  const saving = createAction(async (next: { repos: string; own: string; organizations: string }) => {
    props.set((await ask({ method: 'settings.set', params: next }, 'settings')) as Settings);
  });
  /** What is kept now, as it would be written. The organizations are empty when none was written. */
  const kept = (now: Settings) => ({
    repos: now.repos,
    own: now.own,
    organizations: now.organizationsWritten ? now.organizations.join(', ') : '',
  });
  /** Saves a field when what is written in it is not what is kept. */
  const save = (which: 'repos' | 'own' | 'organizations', written: string) => {
    const now = settings.latest;
    if (!now || written.trim() === kept(now)[which]) return;
    void saving.run({ ...kept(now), [which]: written });
  };
  const name = (path: string) => path.slice(path.lastIndexOf('/') + 1);
  const field = (which: 'repos' | 'own', label: string) => (
    <input
      class="field setting-folder"
      aria-label={label}
      value={settings.latest?.[which] ?? ''}
      onChange={(e) => save(which, e.currentTarget.value)}
    />
  );

  return (
    <>
      <section class="section" aria-labelledby="organizations">
        <div class="section-head">
          <h2 id="organizations">Azure DevOps</h2>
        </div>
        <p class="dim">
          Home asks these organizations for your pull requests and the ones to review. A pull request there
          opens whether or not you have a clone of its repo. Left empty, they are the organizations your
          clones are from.
        </p>
        <div class="rows">
          <div class="row setting-row">
            <span class="table-name">Organizations</span>
            <input
              class="field setting-folder"
              aria-label="The Azure DevOps organizations to ask, by name"
              value={settings.latest?.organizations.join(', ') ?? ''}
              onChange={(e) => save('organizations', e.currentTarget.value)}
            />
            <span class="dim">
              <Show when={settings.latest && !settings.latest.organizationsWritten}>from your clones</Show>
            </span>
          </div>
        </div>
      </section>
      <section class="section" aria-labelledby="folders">
        <div class="section-head">
          <h2 id="folders">Folders</h2>
        </div>
        <p class="dim">
          A pull request or a ticket opens from any clone in your repos folder, whether or not it is open as a
          codespace. The agent works on a pull request in a checkout of its own, in the workbench's folder. It
          is made from your clone when you first ask the agent something, and removed when the pull request is
          completed or abandoned.
        </p>
        <div class="rows">
          <div class="row setting-row">
            <span class="table-name">Your repos</span>
            {field('repos', 'The folder your clones are in')}
            <span class="dim">
              <Show when={settings.latest}>{(s) => count(s().clones, 'clone', 'clones')}</Show>
            </span>
          </div>
          <div class="row setting-row">
            <span class="table-name">The workbench's own</span>
            {field('own', 'The folder the workbench keeps its own things in')}
            <span class="dim">
              <Show when={settings.latest}>
                {(s) => count(s().checkouts.length, 'checkout', 'checkouts')}
              </Show>
            </span>
          </div>
        </div>
        <Show when={saving.error()}>{(error) => <p class="note-failed">{error()}</p>}</Show>
        <Show when={settings.latest?.kept.length}>
          <p class="dim">
            Kept though their pull request ended, because they hold work that was not committed or not pushed:{' '}
            {settings.latest?.kept.map(name).join(', ')}.
          </p>
        </Show>
      </section>
    </>
  );
}

/** Whether Claude Code asks before it edits a file or runs a command, or does anything as Pi does. */
function ClaudeAsks(props: Kept) {
  const settings = props.settings;
  const saving = createAction(async (asks: boolean) => {
    props.set((await ask({ method: 'settings.claude', params: { asks } }, 'settings')) as Settings);
  });
  const asks = () => settings.latest?.claudeAsks ?? false;
  return (
    <div class="row setting-row">
      <span class="table-name">Ask first</span>
      <span class="dim">
        <Show
          when={saving.error()}
          fallback="Claude Code asks you before it edits a file or runs a command. Off, it just does it."
        >
          {(error) => <span class="note-failed">{error()}</span>}
        </Show>
      </span>
      <button
        type="button"
        role="switch"
        class="switch"
        aria-checked={asks()}
        aria-label="Claude Code asks you before it edits a file or runs a command"
        disabled={!settings.latest}
        onClick={() => void saving.run(!asks())}
      >
        <span class="switch-knob" />
        {asks() ? 'On' : 'Off'}
      </button>
    </div>
  );
}

/**
 * Whether an agent is signed in, from what it said when it was last asked. Starting an agent to
 * ask it is slow, so it is asked only when it never was, or when you say to ask again.
 */
function SignedIn(props: { agent: Agent }) {
  knowOffer(props.agent);
  const again = createAction(() => askOffer(props.agent));
  const check = () => (
    <>
      {' '}
      <button type="button" class="link" disabled={again.busy()} onClick={() => void again.run()}>
        {again.busy() ? 'asking it' : 'ask again'}
      </button>
    </>
  );
  return (
    <Show
      when={offerFailed[props.agent] === undefined}
      fallback={
        <span class="note-failed">
          {' '}
          · {offerFailed[props.agent]}
          {check()}
        </span>
      }
    >
      <Show when={offers[props.agent]} fallback={<span class="dim"> · asking it</span>}>
        {(o) => (
          <Show
            when={o().signedIn}
            fallback={
              <span class="note-failed">
                {' '}
                · not signed in. Run {props.agent === 'pi' ? 'pi' : 'claude'} in a terminal to sign in, then
                {check()}
              </span>
            }
          >
            <span class="dim"> · signed in</span>
            {check()}
          </Show>
        )}
      </Show>
    </Show>
  );
}
