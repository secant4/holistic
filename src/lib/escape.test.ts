import { expect, it } from "vitest";
import { addLayer, closeTop } from "./escape";

it("closes one thing per press, the newest first", () => {
  const log: string[] = [];
  const open = (name: string) => {
    const gone = addLayer(() => { log.push(name); gone(); });
    return gone;
  };
  open("drawer");
  const tour = open("tour");
  open("menu");
  expect(closeTop()).toBe(true);
  tour(); // closed by its own button
  expect([closeTop(), closeTop()]).toEqual([true, false]);
  expect(log).toEqual(["menu", "drawer"]);
});
