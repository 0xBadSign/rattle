-- SPDX-License-Identifier: Apache-2.0
import Darwin.InlineAdd
open A64 Darwin.InlineRead

-- From the optimized Mac file-sum image built at 631d6848a0, file offset 54720.
-- The 16 executed instructions after the second load, then ADD. Leave
-- the six skipped words unmapped so a wrong branch cannot fall through.
private def fragment (copy add : BitVec 32) (lo hi : Word) : State :=
  let words : List (BitVec 32) :=
    [copy,0xd2900000,0xf2a00000,0x8b000360,0xaa0003f6,0xd3401e80,0xaa0003f4,
     0xd3401ea0,0xaa0003f5,0xaa2003e0,0xd3403c00,0xaa0003f1,0xaa1103e1,
     0xeb11029f,0x540000e9]
  { pc := 0, sp := 0, mem := fun _ => none,
    regs := fun i => if i.val == 20 then lo else if i.val == 9 then hi else 0,
    code := fun a => if a == 84 then some 0xaa1503e1 else if a == 88 then some add
      else if a % 4 == 0 then words[a/4]? else none }

private def checkAdd : IO Unit := do
  for (lo,hi) in [(0,0),(1,9),(9,1),(255,255)] do
    let some t := Darwin.InlineAdd.toSum (fragment 0xaa0903f5 0x8b150280 lo hi)
      | throw (IO.userError "missed byte path")
    unless t.regs 0 == lo + hi && t.pc == 92 do throw (IO.userError "wrong sum")
  -- Copy X20 instead of X9, or add X20 to itself. Both still yield 510.
  for bad in [fragment 0xaa1403f5 0x8b150280 255 255,
              fragment 0xaa0903f5 0x8b140280 255 255] do
    let some t := run 17 bad | throw (IO.userError "control did not execute")
    unless t.regs 0 == 510 && t.pc == 92 do throw (IO.userError "wrong control sum")
    if (Darwin.InlineAdd.toSum bad).isSome then throw (IO.userError "wrong byte path")
  IO.println "PASS byte sum"

-- LDRB W9, [X10] then LDRB W11, [X10, #1].
def sample (first second : BitVec 32) (v : BitVec 8) : State :=
  { pc := 0, sp := 0, regs := fun i => if i.val == 10 then 64 else 0,
    code := fun pc => if pc == 0 then some first else if pc == 4 then some second else none,
    mem := fun i => if i == 64 then some 255 else if i == 65 then some v else none }

def both (s : State) : Option State := do
  let a ← one 64 64 s
  one 64 65 a

def main : IO Unit := do
  let s := sample 0x39400149 0x3940054b 7
  let some t := both s | throw (IO.userError "missed valid loads")
  unless t.pc == 8 && t.regs 9 == 255 && t.regs 11 == 7 do
    throw (IO.userError "wrong registers")
  -- Equal bytes make a duplicate read invisible in the result registers.
  let duplicate := sample 0x39400149 0x3940014b 255
  let some u := run 2 duplicate | throw (IO.userError "duplicate did not execute")
  unless u.regs 9 == 255 && u.regs 11 == 255 do throw (IO.userError "wrong control")
  let absent := { s with mem := fun i => if i == 64 then some 255 else none }
  for bad in [duplicate, absent, sample 0x3940015f 0x3940054b 7,
      sample 0x79400149 0x3940054b 7, sample 0x39400149 0x3900054b 7] do
    if (both bad).isSome then throw (IO.userError "accepted invalid loads")
  IO.println "PASS byte loads"
  checkAdd
