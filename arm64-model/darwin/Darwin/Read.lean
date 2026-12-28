-- SPDX-License-Identifier: Apache-2.0
import Darwin.Call

/-! Returning reads. The caller supplies a writable, non-wrapping range.
The result says nothing about the contents past the reported prefix. -/
namespace Darwin.Call
open A64

theorem read_buffers (s : State) :
    filledBuffers Rows.read s = [⟨s.regs 1, (s.regs 2).toNat⟩] := rfl

theorem read_success {lib : Nat → Prop} {space maxErrno n : Nat} {s t : State}
    {cell : Word} {filled : List (List (BitVec 8))}
    (h : CallContract lib Rows.read space maxErrno s t cell (.ok n filled)) :
    n ≤ (s.regs 2).toNat ∧ n < 2^63 ∧ t.regs 0 = BitVec.ofNat 64 n ∧
      ∃ bs : List (BitVec 8), filled = [bs] ∧ bs.length = n ∧
        ∀ i, (hi : i < bs.length) → t.mem ((s.regs 1).toNat + i) = some bs[i] := by
  obtain ⟨⟨bound,_⟩,payload,small,ret⟩ := h.result
  refine ⟨bound,small,ret,?_⟩
  rw [read_buffers] at payload
  cases filled with
  | nil => cases payload
  | cons bs rest =>
    cases rest with
    | nil => exact ⟨bs,rfl,payload.1,payload.2.2⟩
    | cons => cases payload

theorem read_outside {lib : Nat → Prop} {space maxErrno : Nat} {s t : State}
    {cell : Word} {reply : Reply}
    (h : CallContract lib Rows.read space maxErrno s t cell reply) (a : Nat)
    (stack : a < s.sp.toNat - space ∨ s.sp.toNat ≤ a) (privateMem : ¬ lib a)
    (outside : a < (s.regs 1).toNat ∨ (s.regs 1).toNat + (s.regs 2).toNat ≤ a) :
    t.mem a = s.mem a := by
  apply h.mem a stack privateMem
  rw [read_buffers]
  rintro ⟨b,hb,inside⟩
  rw [List.mem_singleton] at hb
  subst b
  simp only [inBuffer] at inside
  omega

theorem read_error {lib : Nat → Prop} {space maxErrno e : Nat} {s t : State}
    {cell : Word} (h : CallContract lib Rows.read space maxErrno s t cell (.err e)) :
    1 ≤ e ∧ e ≤ maxErrno ∧ e < 2^31 ∧ readU32 t cell = BitVec.ofNat 32 e ∧
    t.regs 0 = 0xffff_ffff_ffff_ffff#64 := h.result

theorem wrong_length {lib : Nat → Prop} {space maxErrno n : Nat} {s t : State}
    {cell : Word} {bs : List (BitVec 8)} (wrong : bs.length ≠ n) :
    ¬ CallContract lib Rows.read space maxErrno s t cell (.ok n [bs]) := by
  intro h
  obtain ⟨_,_,_,xs,eq,size,_⟩ := read_success h
  cases eq
  exact wrong size

theorem short_read :
    let s : State := {
      regs := fun i => if i = 1 then 32 else if i = 2 then 4 else 0,
      sp := 4096, pc := 0, code := fun _ => none, mem := fun _ => some 0 }
    let t : State := { s with
      regs := fun i => if i = 0 then 1 else s.regs i,
      mem := fun a => if a = 32 then some 65 else s.mem a }
    Requires s 16 ∧ CallContract (fun _ => False) Rows.read 16 107 s t 0 (.ok 1 [[65]]) := by
  intro s t
  refine ⟨⟨by decide,by unfold StackWindowNoWrap; decide⟩,rfl,rfl,?_,rfl,?_,?_⟩
  · intro i lo _
    have ne : i ≠ 0 := by intro eq; subst eq; omega
    simp [t,ne]
  · intro a _ _ outside
    have ne : a ≠ 32 := by
      intro eq
      subst a
      apply outside
      rw [read_buffers]
      exact ⟨_,List.mem_singleton_self _,by decide,by decide⟩
    simp [t,ne]
  · refine ⟨⟨by decide,trivial⟩,?_,by decide,rfl⟩
    rw [read_buffers]
    refine ⟨rfl,by decide,?_⟩
    intro i hi
    have zero : i = 0 := by simp at hi; omega
    subst i
    rfl

/-- With a non-wrapping destination the reported bytes are readable by A64.
A real caller must also supply writable memory for the request. -/
theorem read_prefix {lib : Nat → Prop} {space maxErrno n : Nat} {s t : State}
    {cell : Word} {bs : List (BitVec 8)}
    (h : CallContract lib Rows.read space maxErrno s t cell (.ok n [bs]))
    (fits : (s.regs 1).toNat + (s.regs 2).toNat ≤ 2^64)
    (i : Nat) (hi : i < bs.length) :
    A64.readByte t (s.regs 1 + BitVec.ofNat 64 i) = bs[i] := by
  obtain ⟨bound,_,_,xs,eq,len,bytes⟩ := read_success h
  cases eq
  unfold A64.readByte
  have addr : (s.regs 1 + BitVec.ofNat 64 i).toNat = (s.regs 1).toNat + i := by
    rw [BitVec.toNat_add,BitVec.toNat_ofNat,Nat.mod_eq_of_lt (show i < 2^64 by omega),
      Nat.mod_eq_of_lt (by omega)]
  simp only [addr,bytes i hi]

theorem wrong_byte {lib : Nat → Prop} {space maxErrno n : Nat} {s t : State}
    {cell : Word} {bs : List (BitVec 8)} (i : Nat) (hi : i < bs.length)
    (wrong : t.mem ((s.regs 1).toNat + i) ≠ some bs[i]) :
    ¬ CallContract lib Rows.read space maxErrno s t cell (.ok n [bs]) := by
  intro h
  obtain ⟨_,_,_,xs,eq,_,bytes⟩ := read_success h
  cases eq
  exact wrong (bytes i hi)

theorem excess_count {lib : Nat → Prop} {space maxErrno n : Nat} {s t : State}
    {cell : Word} {filled : List (List (BitVec 8))} (excess : (s.regs 2).toNat < n) :
    ¬ CallContract lib Rows.read space maxErrno s t cell (.ok n filled) := by
  intro h
  exact Nat.not_lt_of_ge (read_success h).1 excess

/-- The byte immediately after the requested range stays unchanged on either return. -/
theorem read_canary {lib : Nat → Prop} {space maxErrno : Nat} {s t : State}
    {cell : Word} {reply : Reply}
    (h : CallContract lib Rows.read space maxErrno s t cell reply)
    (a : Nat) (edge : a = (s.regs 1).toNat + (s.regs 2).toNat)
    (stack : a < s.sp.toNat - space ∨ s.sp.toNat ≤ a) (outside : ¬ lib a) :
    t.mem a = s.mem a :=
  read_outside h a stack outside (.inr (by omega))

theorem zero_count {lib : Nat → Prop} {space maxErrno : Nat} {s t : State}
    {cell : Word} {filled : List (List (BitVec 8))}
    (h : CallContract lib Rows.read space maxErrno s t cell (.ok 0 filled)) :
    filled = [[]] := by
  obtain ⟨_,_,_,xs,eq,size,_⟩ := read_success h
  rw [eq,List.eq_nil_of_length_eq_zero size]

theorem read_lookup :
    Rows.findByMirName "read" = some Rows.read ∧ Rows.findBySymbol "_read" = some Rows.read ∧
    Rows.findByMirName "write" = some Rows.write ∧ Rows.findBySymbol "_write" = some Rows.write := by
  decide
end Darwin.Call
