-- SPDX-License-Identifier: Apache-2.0
import Darwin.Write.Stage

/-! Non-vacuity checks for the actual stub with synthetic libSystem calls. -/

open A64 Darwin.Call
set_option maxRecDepth 4096

namespace Darwin.Write

-- Concrete test state, with synthetic resolved targets and library memory.
def demo : State := {
  regs := fun i => if i = 27 then 0x100000000 else if i = 30 then 0x100004000
    else if i = 2 then 10 else if i = 1 then 0x100001000 else 1
  sp := 0x16f000000
  pc := 0x1000b46b4
  code := fun a => (pack stageBytes)[(a - 0x1000b46b4) / 4]?
  mem := fun a => if a = 0x103714018 then some 0x80 else
    if a = 0x103714008 then some 0x40 else
    if (0x103714018 < a ∧ a < 0x103714020) ∨ (0x103714008 < a ∧ a < 0x103714010) then some 0 else
    if a < 0x1000b46b4 then none else stageBytes[a - 0x1000b46b4]?
}

def privateArea (i : Nat) : Prop := 0x200000000 ≤ i
theorem demo_image : LoadedStage demo 4096 privateArea := by
  constructor
  · change loaded demo.code demo.pc (pack stageBytes)
    repeat' first | exact True.intro | refine And.intro rfl ?_
  · intro i hi
    change demo.mem (0x1000b46b4+i) = _
    simp only [demo,Nat.add_sub_cancel_left]
    repeat' first | rfl | omega | split
  · decide
  · decide
  · decide
  · intro i _ hi
    change i < 0x16f000000 at hi
    unfold privateArea; omega
  · intro i hi
    have aux : (slotAddr errorSlot demo).toNat = 0x103714008 := rfl
    have pc : demo.pc.toNat = 0x1000b46b4 := rfl
    simp only [inTable,inSlot,aux,pc] at hi
    unfold privateArea; omega

theorem demo_error (t : State) : ∃ u, CallContract privateArea Rows.write 4096 107 t u
    0x200000000 (.err 60) := by
  let u : State := { t with
    pc := t.regs 30
    regs := fun i => if i = 0 then 0xffffffffffffffff else t.regs i
    mem := fun a => if a = 0x200000000 then some 60
      else if 0x200000000 < a ∧ a < 0x200000004 then some 0 else t.mem a }
  refine ⟨u,rfl,rfl,?_,rfl,?_,?_⟩
  · intro i lo _
    have ne : i ≠ 0 := by intro he; subst i; omega
    simp [u,ne]
  · intro a _ out _
    unfold privateArea at out
    simp only [u]; repeat' first | rfl | omega | split
  · refine ⟨by decide,by decide,by decide,?_,rfl⟩
    simp [readU32,readByteNat,u] <;> decide

theorem demo_result : ∃ t u v w y, run 11 demo = some t ∧ t.pc = 0x80 ∧
    CallContract privateArea Rows.write 4096 107 t u 0x200000000 (.err 60) ∧
    run 7 u = some v ∧ v.pc = 0x40 ∧ ErrorReturn v w 0x200000000 ∧
    run 10 w = some y ∧ restored demo y (-110) := by
  have ready : Requires demo (4096+16) := ⟨by decide,by unfold StackWindowNoWrap; decide⟩
  obtain ⟨t,rt,_,pc,_,_,_,_,failed⟩ := stage_write demo_image ready
  obtain ⟨u,reply⟩ := demo_error t
  obtain ⟨v,rv,vp,_,_,finish⟩ := failed u 107 _ 60 reply (by decide)
  let w : State := {v with pc := v.regs 30, regs := fun i => if i = 0 then 0x200000000 else v.regs i}
  have back : ErrorReturn v w 0x200000000 := ⟨rfl,rfl,rfl,rfl,rfl,fun _ _ _ => rfl⟩
  obtain ⟨y,ry,result⟩ := finish w back (fun _ _ => rfl)
  exact ⟨t,u,v,w,y,rt,pc,reply,rv,vp,back,ry,result⟩

theorem demo_short : ∃ t u y, run 11 demo = some t ∧ (t.regs 2).toNat = 10 ∧
    CallContract privateArea Rows.write 4096 107 t u 0x200000000 (.ok 3 []) ∧
    run 4 u = some y ∧ restored demo y 3 := by
  have ready : Requires demo (4096+16) := ⟨by decide,by unfold StackWindowNoWrap; decide⟩
  obtain ⟨t,rt,_,_,_,_,len,success,_⟩ := stage_write demo_image ready
  have ten : (t.regs 2).toNat = 10 := len
  let u : State := {t with pc := t.regs 30, regs := fun i => if i = 0 then 3 else t.regs i}
  have reply : CallContract privateArea Rows.write 4096 107 t u 0x200000000 (.ok 3 []) := by
    refine ⟨rfl,rfl,?_,rfl,fun _ _ _ _ => rfl,?_⟩
    · intro i lo _
      have ne : i ≠ 0 := by intro he; subst i; omega
      simp [u,ne]
    · refine ⟨⟨?_,by decide,True.intro⟩,True.intro,by decide,rfl⟩
      change 3 ≤ (t.regs 2).toNat
      omega
  obtain ⟨_,_,y,ry,result⟩ := success u 107 _ 3 _ reply
  exact ⟨t,u,y,rt,ten,reply,ry,result⟩

end Darwin.Write
