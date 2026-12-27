import type { Metadata } from "next";
import Enter from "./enter";

export const metadata: Metadata = {
  title: "Nox",
};

export default function EnterPage() {
  return <Enter />;
}
