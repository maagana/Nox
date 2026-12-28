import { Heading, Page } from "./page-parts";

// Any address without a page. The build makes this 404.html, and the Worker answers with it.
export default function NotFound() {
  return (
    <Page>
      <div className="select-none">
        <Heading title="404" line="Page not found" />
      </div>
    </Page>
  );
}
