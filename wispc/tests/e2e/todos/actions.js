const box = document.querySelector("input");
for (const t of ["one", "two", "three"]) {
  box.value = t;
  box.dispatchEvent(new Event("input"));
  box.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
}
// type into the third row's note, then delete the middle row: the note must survive
const notes = () => document.querySelectorAll('input[placeholder="note"]');
notes()[2].value = "kept";
const rows = () => [...document.querySelectorAll(".w-row")].slice(1);
rows()[0].querySelectorAll("button")[0].click(); // "one" done
rows()[1].querySelectorAll("button")[1].click(); // delete "two"
console.log("note after delete: " + notes()[1].value);
console.log("rows: " + rows().length);
