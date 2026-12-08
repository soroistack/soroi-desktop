import type { DesktopApp } from "./apps";
import { CodeText } from "./CodeText";
import { THEMES } from "./links";
import { APP_SETTINGS, type SettingKey } from "./settings";

const THEME_MEANING = `\`system\` follows your GTK theme. Or a fixed theme: ${THEMES.map((t) => `\`${t.key}\``).join(", ")}.`;

export function AppConfig({ app }: { app: DesktopApp }) {
  const settings = APP_SETTINGS[app.id];
  if (!settings) return null;
  const { file, writes, keys = [], example, note, files = [], guides = [] } = settings;
  const intro = !file
    ? undefined
    : writes
      ? `${app.name} keeps its settings in \`${file}\`, one \`key=value\` per line. It writes the file when you change a setting in the window, so edit it by hand while ${app.name} is closed. Lines it does not know are skipped.`
      : `${app.name} reads \`${file}\`, one \`key = value\` per line. It never writes the file, and every key is optional.`;
  return (
    <section id="settings" className="scroll-mt-8">
      <div className="mx-auto grid max-w-6xl grid-cols-1 gap-10 px-4 py-16 sm:px-6 lg:grid-cols-12 lg:gap-16">
        <div className="lg:col-span-4">
          <h2 className="text-3xl font-bold tracking-tight">Settings</h2>
          <div className="mt-4 flex flex-col gap-4 leading-relaxed text-pretty text-subtle">
            {intro && (
              <p>
                <CodeText text={intro} />
              </p>
            )}
            {note && (
              <p>
                <CodeText text={note} />
              </p>
            )}
          </div>
        </div>
        <div className="flex min-w-0 flex-col gap-10 lg:col-span-8">
          {file && keys.length > 0 && (
            <div className="min-w-0">
              <h3 className="font-mono text-sm break-all text-iris">{file}</h3>
              <KeyList keys={keys} />
            </div>
          )}
          {example && (
            <div className="min-w-0">
              <h3 className="font-mono text-sm text-iris">Example</h3>
              <pre className="mt-3 overflow-x-auto rounded-xl bg-surface px-4 py-3.5 font-mono text-sm leading-relaxed ring-1 ring-hl-low">
                {example}
              </pre>
            </div>
          )}
          {files.length > 0 && (
            <div className="min-w-0">
              <h3 className="font-mono text-sm text-iris">{file ? "Other files" : "Files"}</h3>
              <dl className="mt-3 divide-y divide-hl-low border-y border-hl-low">
                {files.map((f) => (
                  <div key={f.paths[0]} className="py-4">
                    <dt className="flex flex-col gap-1 font-mono text-sm break-all text-text [font-variant-ligatures:none]">
                      {f.paths.map((p) => (
                        <span key={p}>{p}</span>
                      ))}
                    </dt>
                    <dd className="mt-2 leading-relaxed text-subtle">
                      <CodeText text={f.holds} />
                    </dd>
                  </div>
                ))}
              </dl>
            </div>
          )}
          {guides.map((g) => (
            <div key={g.title} className="min-w-0">
              <h3 className="text-lg font-semibold tracking-tight text-text">{g.title}</h3>
              <div className="mt-3 flex flex-col gap-3 leading-relaxed text-pretty text-subtle">
                {g.text.map((t) => (
                  <p key={t}>
                    <CodeText text={t} />
                  </p>
                ))}
              </div>
              {g.example && (
                <pre className="mt-4 overflow-x-auto rounded-xl bg-surface px-4 py-3.5 font-mono text-sm leading-relaxed ring-1 ring-hl-low">
                  {g.example}
                </pre>
              )}
              {g.keys && <KeyList keys={g.keys} defaults={false} />}
            </div>
          ))}
          {(file || files.length > 0) && (
            <p className="text-sm leading-relaxed text-muted">
              <CodeText
                text={
                  "On macOS, `~/.config`, `~/.local/share` and `~/.local/state` are `~/Library/Application Support`, and `~/.cache` is `~/Library/Caches`. On Linux they follow `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME` and `XDG_CACHE_HOME` when you set them."
                }
              />
            </p>
          )}
        </div>
      </div>
    </section>
  );
}

function KeyList({ keys, defaults = true }: { keys: SettingKey[]; defaults?: boolean }) {
  return (
    <dl className="mt-3 divide-y divide-hl-low border-y border-hl-low">
      {keys.map((k) => (
        <div key={k.key} className="grid grid-cols-1 gap-1 py-4 sm:grid-cols-[minmax(0,15rem)_1fr] sm:gap-5">
          <dt className="min-w-0">
            <span className="font-mono text-sm break-words text-text">{k.key}</span>
            {defaults && (
              <span className="mt-1 block text-sm break-words text-muted">
                Default {k.default ? <span className="font-mono whitespace-pre-wrap">{k.default}</span> : "empty"}
              </span>
            )}
          </dt>
          <dd className="leading-relaxed text-subtle">
            <CodeText text={k.meaning ?? THEME_MEANING} />
          </dd>
        </div>
      ))}
    </dl>
  );
}
