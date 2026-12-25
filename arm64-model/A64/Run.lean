-- Copyright 2026 Open Rattle contributors
-- SPDX-License-Identifier: Apache-2.0
module

public import A64.Exec
public import A64.State

public section

namespace A64

/-! Multi-step execution, loaded instruction words, and the function-return relation. -/

/-- A finite budget. -/
def run : Nat → State → Option State
  | 0, s => some s
  | n+1, s => step s >>= run n

def loaded (code : Nat → Option (BitVec 32)) : Word → List (BitVec 32) → Prop
  | _, [] => True
  | pc, w :: ws => code pc.toNat = some w ∧ loaded code (pc + 4) ws

/-- The caller can observe every register, the flags, and all memory
outside the space used by the callee. -/
structure Returns (s t : State) (result : Word) (space : Nat) : Prop where
  value : t.regs 0 = result
  other : ∀ i, i ≠ 0 → t.regs i = s.regs i
  pc : t.pc = s.regs 30
  sp : t.sp = s.sp
  flags : t.flags = s.flags
  code : t.code = s.code
  mem : ∀ a : Nat, a < s.sp.toNat - space ∨ s.sp.toNat ≤ a → t.mem a = s.mem a

end A64

end -- public section
