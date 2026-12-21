import { useState } from "react";

import { AppPicker } from "./AppPicker";
import { InstallBox } from "./InstallBox";
import { Section } from "./Section";

export function InstallSection() {
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set(["dayglass", "lookout"]));
  return (
    <Section id="install" title="Install" text={<p>Tick the apps you want, then copy one command that installs them all.</p>}>
      <div className="flex flex-col gap-8">
        <AppPicker picked={picked} onChange={setPicked} />
        <InstallBox picked={picked} />
      </div>
    </Section>
  );
}
