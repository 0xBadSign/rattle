-- SPDX-License-Identifier: Apache-2.0
import Darwin.Write.Stage

open Darwin.Write

def main (args : List String) : IO Unit := do
  let [old, middle, latest] := args | throw (IO.userError "expected three compiler paths")
  for (file,r,layout,other) in [(old,0xa89c10,Placement.original,Placement.moved),
      (middle,0xa8a76c,.moved,.original),(latest,0xa8b490,.moved,.original)] do
    let b ← IO.FS.readBinFile file
    for (offset,op,wrong) in [(r,Op.read,Op.write),(0xb46b4,.write,.read),(0xf9f20,.write,.read)] do
      let slice := b.extract offset (offset+220)
      unless matchesStub b offset op layout do throw (IO.userError s!"missing stub in {file} at {offset}")
      if matchesStub b offset wrong layout || matchesStub b offset op other ||
         matchesStub (slice.extract 0 219) 0 op layout then throw (IO.userError "selection")
      for i in [:220] do
        if matchesStub (slice.set! i (slice[i]! ^^^ 1)) 0 op layout then
          throw (IO.userError s!"accepted change {i}")
      IO.println s!"PASS {file} {offset} exact, wrong operation, layout, truncation and 220 changes rejected"
