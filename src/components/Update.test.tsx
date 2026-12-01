import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { inline } from "./Update";

describe("release note markup", () => {
  it("renders backticks as code and keeps bold", () => {
    render(<span>{inline("Lists live in `src-tauri/data/` and **Open Anyway**")}</span>);
    expect(screen.getByText("src-tauri/data/").tagName).toBe("CODE");
    expect(screen.getByText("Open Anyway").tagName).toBe("STRONG");
  });
});
