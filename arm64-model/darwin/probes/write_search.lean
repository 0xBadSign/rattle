-- SPDX-License-Identifier: Apache-2.0
import Darwin.WriteSearch

open A64 Darwin.Stream Darwin.StartupSearch Darwin.ReadSearch Darwin.WriteSearch

private def patch (b : ByteArray) (pos : Nat) (bytes : List UInt8) : ByteArray :=
  bytes.foldl (fun (p, a) x => (p+1, a.set! p x)) (pos, b) |>.2

def main (args : List String) : IO Unit := do
  let [orig,xorFile] := args | throw (IO.userError "expected addition and XOR images")
  let b ← IO.FS.readBinFile orig
  unless b.size == 215312 && b.extract 0x1c6ec 0x1c6f0 == ByteArray.mk #[31,4,0,177] &&
      b.extract 0x2bff0 0x2bff8 == ByteArray.mk (Array.replicate 8 0) do
    throw (IO.userError "unexpected layout")
  -- Relocate the first instruction after each write to padding and return.
  let moved := patch (patch b 0x1c6ec [65, 62, 0, 20]) 0x2bff0 [31, 4, 0, 177, 191, 193, 255, 23]
  for (image,old) in [(b,true),(moved,false)] do
    let some s := bootBySearch image | throw (IO.userError "boot")
    let some t := readToWrite s 0xffff | throw (IO.userError "write")
    unless checkLine t 510 do throw (IO.userError "line")
    unless (observedFinish [1,2,1] t).isSome == old do throw (IO.userError "fixed result")
    for plan in [[4],[1,2,1],[1,1,1,1]] do
      let some last := observedDynamic plan t | throw (IO.userError "finish")
      unless last.pc == exitTarget && last.regs 0 == 0 do throw (IO.userError "exit")
    for plan in [[],[0,4],[3],[5],[2,3],[4,1]] do
      if (observedDynamic plan t).isSome then throw (IO.userError "invalid plan")
    IO.println s!"PASS fixed={old}, 510 LF, 3 valid plans and 6 invalid plans, exit zero requested"
  unless (Darwin.WriteSearch.replay moved 0xffff [1,2,1]).isSome do throw (IO.userError "full replay")
  let x ← IO.FS.readBinFile xorFile
  let some s := bootBySearch x | throw (IO.userError "XOR boot")
  let some u := readToWrite s 0xffff | throw (IO.userError "XOR write")
  unless checkLine u 0 && !checkLine u 510 do throw (IO.userError "XOR value")
  IO.println "PASS extended full replay, XOR control reaches 0 and fails the 510 check"
