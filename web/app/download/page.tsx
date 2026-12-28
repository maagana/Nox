import { Corner, Heading, Page } from "../page-parts";
import Versions from "./versions";

export default function Download() {
  return (
    <Page>
      <Corner href="/">Enter</Corner>
      <div className="flex w-full max-w-sm flex-col gap-8 select-none">
        <Heading title="Download Nox" line="Choose your computer" />
        <Versions />
      </div>
    </Page>
  );
}
