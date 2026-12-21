# RAG Evaluation Report — IT Company Rule Book

**Evaluation scope:** Questions 1–30  
**Retrieval mode:** Hybrid  
**Generation model:** GPT-4.1-mini  
**Source document:** *IT Company Rule Book — Northstar Digital Solutions*  
**Report purpose:** Record the questions, generated answers, latency, cost, citations, and a detailed investigation plan for citation alignment and citation accuracy.

> **Important evaluation note:** This report evaluates the outputs supplied for this test. A citation's displayed chunk heading is not enough to prove that the citation is wrong: the chunk may contain multiple sections. To confirm a citation defect, inspect the exact retrieved chunk text and the source-span mapping. The labels “incorrect-looking” and “needs verification” are provisional until that inspection is completed.

---

# 1. Executive summary

The first 30 test outputs show generally strong answer generation. The system answers direct policy questions accurately and often combines relevant rules for multi-part scenarios. The main concern is the reliability and traceability of citations.

Three related but distinct issues need to be measured separately:

1. **Citation alignment:** Does each citation point to the source passage that supports the specific claim beside it?
2. **Citation accuracy:** Does the cited passage actually entail or substantiate the claim, without contradiction or unsupported additions?
3. **Citation verification/filtering:** Does the verification stage retain genuinely relevant sources and reject irrelevant or weak ones?

A chunk heading that appears unrelated may indicate incorrect retrieval, stale metadata, multi-section chunking, or a citation-rendering problem. It does not, by itself, establish which stage failed.

## 1.1 Aggregate performance

| Batch | Questions | Average latency | Total cost | Average cost/question |
|---|---:|---:|---:|---:|
| Q1–Q10 | 10 | 1.859 s | $0.011939 | $0.001194 |
| Q11–Q20 | 10 | 2.013 s | $0.012097 | $0.001210 |
| Q21–Q30 | 10 | 2.630 s | $0.013320 | $0.001332 |
| **Q1–Q30** | **30** | **2.168 s** | **$0.037356** | **$0.001245** |

*Latency averages are calculated from the individual timings supplied. Costs are the reported per-question values summed together.*

## 1.2 Overall qualitative assessment

| Area | Current assessment | Notes |
|---|---|---|
| Direct factual retrieval | Strong | Most direct answers are accurate and concise. |
| Contextual understanding | Strong | The model generally interprets the policy correctly. |
| Multi-hop reasoning | Promising/strong | It combines multiple policy areas in scenario questions. |
| Unsupported-information handling | Promising | Q19 appropriately distinguishes missing exact steps from related incident policy. |
| Citation alignment | Needs investigation | Some displayed chunk headings appear unrelated to the claims. |
| Citation accuracy | Not yet established | Exact cited chunk text and source spans must be checked. |
| Citation verification | Needs investigation | Q21 and Q27 had relevant-looking citations filtered out. |
| Latency | Good initial baseline | More repeated runs are needed to assess variance and cold-start effects. |
| Cost | Low in this test | Cost should be compared against quality and production workload. |

---

# 2. Complete question and answer log

The answers below preserve the substance of the supplied RAG outputs. Timings, costs, and citation metadata are reproduced from the test results.

## Batch 1 — Basic retrieval (Q1–Q10)

### Q1. What is the primary purpose of the company's Rule Book?

**Latency:** 5592 ms  
**Cost:** $0.001199

**RAG answer:**

The primary purpose of the company's Rule Book is to establish the basic standards expected of everyone working with Northstar Digital Solutions in order to maintain a professional, respectful, secure, and productive workplace [1].

**Citations:**
- [1] chunk 0 — `IT COMPANY RULE BOOK`

**Assessment:** Excellent. The answer accurately captures the document's purpose and workplace objectives.

### Q2. Who must follow the company's policies?

**Latency:** 1792 ms  
**Cost:** $0.001199

**RAG answer:**

All personnel working with Northstar Digital Solutions, including employees, interns, contractors, and temporary staff, are expected to read, understand, and follow the company's policies as established in the Rule Book [1].

**Citations:**
- [1] chunk 0 — `IT COMPANY RULE BOOK`

**Assessment:** Excellent. All four personnel categories are correctly identified.

### Q3. What should an employee do if they expect to arrive late?

**Latency:** 1611 ms  
**Cost:** $0.001179

**RAG answer:**

If an employee expects to be late, they must notify their manager as early as reasonably possible and follow the company's attendance procedure [1].

**Citations:**
- [1] chunk 0 — `IT COMPANY RULE BOOK`

**Assessment:** Excellent. The answer preserves the early-notification requirement.

### Q4. How should employees request planned leave?

**Latency:** 1628 ms  
**Cost:** $0.001169

**RAG answer:**

Employees should submit leave requests through the designated process and obtain approval before taking leave, except in emergencies [1].

**Citations:**
- [1] chunk 0 — `IT COMPANY RULE BOOK`

**Assessment:** Excellent. The approval requirement and emergency exception are both included.

### Q5. What are the company's expectations regarding workplace attire?

**Latency:** 1280 ms  
**Cost:** $0.001207

**RAG answer:**

The company expects employees to maintain clean, appropriate attire suitable for their role, work environment, and client-facing responsibilities. For client meetings, presentations, and official events, a more formal standard of dress may be required [1].

**Citations:**
- [1] chunk 1 — `3. Working Hours, Attendance and Leave`

**Assessment:** Answer is excellent. Citation heading is unexpected: the relevant policy is Section 5, `Dress and Client Interaction`. Inspect the actual chunk before concluding that the citation is wrong.

### Q6. What should employees do before joining a scheduled meeting?

**Latency:** 1206 ms  
**Cost:** $0.001162

**RAG answer:**

Before joining a scheduled meeting, employees should join on time and arrive prepared [1].

**Citations:**
- [1] chunk 1 — `3. Working Hours, Attendance and Leave`

**Assessment:** Answer is correct. The relevant source is the meeting-etiquette rule in Section 4, `Workplace and Remote-Work Etiquette`. The displayed heading needs verification.

### Q7. What is the company's policy on sharing passwords?

**Latency:** 1639 ms  
**Cost:** $0.001282

**RAG answer:**

The company's policy on sharing passwords is that employees must never share passwords, authentication codes, recovery codes, or access tokens. IT staff will not ask employees to disclose their passwords or one-time authentication codes. Employees should use unique, strong passwords for company accounts, enable multi-factor authentication where supported or required, and use the company-approved password manager if provided. They must also report suspected phishing messages or unauthorized account access to the IT or security team [1][2].

**Citations:**
- [1] chunk 1 — `3. Working Hours, Attendance and Leave`
- [2] chunk 2 — `7. Passwords and Account Security`

**Assessment:** Answer is excellent. Citation [2] is clearly relevant by heading. Citation [1] appears unrelated unless that chunk contains additional security text.

### Q8. Where should employees store their work files?

**Latency:** 1177 ms  
**Cost:** $0.001174

**RAG answer:**

Employees should store their work files only in approved company locations according to the company's policy on acceptable use of company technology [1].

**Citations:**
- [1] chunk 1 — `3. Working Hours, Attendance and Leave`

**Assessment:** Answer is correct. The directly relevant policy is Section 6, `Acceptable Use of Company Technology`. Verify whether the cited chunk includes that section.

### Q9. Are employees allowed to install unapproved software?

**Latency:** 1142 ms  
**Cost:** $0.001194

**RAG answer:**

No, employees are not allowed to install unapproved software. The rule book states that employees must avoid installing unapproved applications or bypassing security controls on company devices and systems [1].

**Citations:**
- [1] chunk 1 — `3. Working Hours, Attendance and Leave`

**Assessment:** Answer is excellent. The directly relevant source is Section 6, `Acceptable Use of Company Technology`. The displayed heading is unexpected.

### Q10. What should employees do when they discover a lost company device?

**Latency:** 1520 ms  
**Cost:** $0.001174

**RAG answer:**

Employees must report lost devices immediately to the designated manager or security contact as part of incident reporting procedures [2][5].

**Citations:**
- [2] chunk 2 — `7. Passwords and Account Security`
- [5] chunk 3 — `11. Incident Reporting`

**Assessment:** Answer is good. Section 11 is relevant to reporting incidents. Section 6, `Acceptable Use of Company Technology`, also directly states that lost devices must be reported. Check whether the citation set includes the most direct source.

---

## Batch 2 — Contextual understanding (Q11–Q20)

### Q11. Can an employee use company equipment for personal purposes?

**Latency:** 3896 ms  
**Cost:** $0.001188

**RAG answer:**

Limited personal use of company equipment may be allowed where company policy permits, provided it does not interfere with work, create security risks, or incur unreasonable costs [1].

**Citations:**
- [1] chunk 1 — `3. Working Hours, Attendance and Leave`

**Assessment:** Answer is excellent. The relevant rule is in Section 6, `Acceptable Use of Company Technology`. Verify the chunk contents and heading metadata.

### Q12. Is it acceptable to upload proprietary source code to a public repository?

**Latency:** 1647 ms  
**Cost:** $0.001200

**RAG answer:**

No, it is not acceptable to upload proprietary source code to a public repository. The rule book explicitly states that employees must not publish proprietary code, internal documentation, or credentials in public repositories [1].

**Citations:**
- [1] chunk 2 — `7. Passwords and Account Security`

**Assessment:** Answer is excellent. The direct source is Section 9, `Software Development and Code Management`. The displayed heading is unexpected.

### Q13. What should an employee do before introducing a third-party software library?

**Latency:** 2178 ms  
**Cost:** $0.001189

**RAG answer:**

Before introducing a third-party software library, an employee must check the licensing, security, and project requirements of the library according to the company's approved development workflow [1].

**Citations:**
- [1] chunk 2 — `7. Passwords and Account Security`

**Assessment:** Answer is excellent. The relevant source is Section 9, `Software Development and Code Management`.

### Q14. Can employees submit confidential customer information to public AI tools?

**Latency:** 1889 ms  
**Cost:** $0.001193

**RAG answer:**

No, employees must not submit customer personal data, confidential business information, private source code, passwords, or access tokens to public AI tools unless specifically approved by the company [1].

**Citations:**
- [1] chunk 2 — `7. Passwords and Account Security`

**Assessment:** Answer is excellent. The direct source is Section 10, `Artificial Intelligence and External Tools`.

### Q15. What should an employee do if they cannot meet an assigned deadline?

**Latency:** 1654 ms  
**Cost:** $0.001192

**RAG answer:**

If an employee cannot meet an assigned deadline, they should inform the responsible manager as soon as possible, explain the reason for the delay, and propose a revised plan [1].

**Citations:**
- [1] chunk 3 — `11. Incident Reporting`

**Assessment:** Answer is excellent. The directly relevant source is Section 12, `Tasks, Deadlines and Quality Standards`.

### Q16. Can an employee share internal meeting recordings with external people?

**Latency:** 1195 ms  
**Cost:** $0.001193

**RAG answer:**

No, employees must not share meeting recordings, screenshots, or internal discussions without authorization, which implies they cannot share internal meeting recordings with external people unless authorized to do so [3].

**Citations:**
- [3] chunk 3 — `11. Incident Reporting`

**Assessment:** Answer is excellent. The relevant source is Section 13, `Communication and Meetings`. The answer correctly preserves the authorization exception.

### Q17. What responsibilities do employees have when working remotely?

**Latency:** 1608 ms  
**Cost:** $0.001290

**RAG answer:**

Employees working remotely have the following responsibilities:

- They must remain reasonably reachable during agreed working hours.
- They must protect confidential information from being seen or heard by unauthorized people.
- They should use a professional display name and communicate respectfully in remote meetings.
- They should join scheduled meetings on time and arrive prepared.
- Flexible or remote-work arrangements may be governed by a separate written agreement, which employees must follow.

These points ensure professionalism, security, and effective communication while working remotely [1].

**Citations:**
- [1] chunk 1 — `3. Working Hours, Attendance and Leave`

**Assessment:** Answer is very good. It combines remote-work rules from Section 4 and meeting rules from Section 13. A citation to each supporting section would provide better traceability.

### Q18. Why should employees use multi-factor authentication?

**Latency:** 1094 ms  
**Cost:** $0.001179

**RAG answer:**

Employees should use multi-factor authentication wherever it is supported or required to enhance account security and protect company accounts from unauthorized access [1][2].

**Citations:**
- [1] chunk 1 — `3. Working Hours, Attendance and Leave`
- [2] chunk 2 — `7. Passwords and Account Security`

**Assessment:** Answer is good. Section 7 is directly relevant. The first citation appears unrelated unless its actual text contains the MFA rule.

### Q19. What should an employee do if they accidentally disclose confidential information?

**Latency:** 3281 ms  
**Cost:** $0.001307

**RAG answer:**

The provided sources do not explicitly state the exact steps an employee should take if they accidentally disclose confidential information. However, based on the incident reporting policy, employees are required to report suspected security incidents, data leaks, accidental disclosures, or service disruptions promptly to the designated manager or security contact and preserve relevant evidence without concealing or independently investigating incidents beyond their authorization [1][4]. Therefore, if an employee accidentally discloses confidential information, they should promptly report the incident to the appropriate manager or security contact following the company's incident reporting procedures.

**Citations:**
- [1] chunk 2 — `7. Passwords and Account Security`
- [4] chunk 3 — `11. Incident Reporting`

**Assessment:** Excellent handling of an implied scenario. The answer clearly acknowledges that the exact scenario-specific procedure is not separately stated, then applies the incident-reporting policy. Section 11 is directly relevant.

### Q20. Can an employee deploy unreviewed code directly to production?

**Latency:** 1689 ms  
**Cost:** $0.001166

**RAG answer:**

No, an employee must not deploy unreviewed or unauthorized changes to production systems [1].

**Citations:**
- [1] chunk 2 — `7. Passwords and Account Security`

**Assessment:** Answer is excellent. The directly relevant source is Section 9, `Software Development and Code Management`.

---

## Batch 3 — Multi-hop reasoning (Q21–Q30)

### Q21. An employee loses their company laptop while travelling. What steps should they take, and what security responsibilities apply?

**Latency:** 3651 ms  
**Cost:** $0.001304

**RAG answer:**

If an employee loses their company laptop while travelling, they must immediately report the lost device to the designated manager or security contact. They should also report any suspicious activity or suspected compromise promptly. Employees are responsible for locking devices when unattended and protecting confidential information from unauthorized access. They must not conceal incidents or investigate beyond their authorization but preserve relevant evidence for the security team. Additionally, employees must avoid storing work files outside approved company locations and ensure devices have updated operating systems and applications to maintain security [1][4][11].

**Verified citations:**
- [1] chunk 1 — `3. Working Hours, Attendance and Leave`
- [4] chunk 2 — `7. Passwords and Account Security`
- [11] filtered out by citation verification

**Assessment:** Very good overall. The answer combines lost-device reporting, general device security, confidentiality, approved storage, updates, and incident handling. Some points are general security responsibilities rather than immediate lost-device steps. Citation [11] was filtered out even though the reported incident procedure appears directly relevant. Investigate the verifier decision.

### Q22. A developer wants to use an external AI tool to debug proprietary source code. Which policies should they consider before doing so?

**Latency:** 3565 ms  
**Cost:** $0.001558

**RAG answer:**

The developer should consider the following policies before using an external AI tool to debug proprietary source code:

**Artificial Intelligence and External Tools:** Employees may use AI assistants and external services only in accordance with company guidance. They must not submit customer personal data, confidential business information, private source code, passwords, or access tokens to public AI tools unless specifically approved. AI-generated code, text, and analysis must be reviewed for accuracy, security, licensing, and suitability before use [1].

**Software Development and Code Management:** Source code must be stored in company-approved repositories, and proprietary code must not be published in public repositories. Secrets must be kept out of source code and managed using approved secret-management systems [1].

**Confidentiality and Data Protection:** Employees must access only the information required for their duties, share confidential information only with authorized recipients through approved channels, and avoid copying confidential information to personal email, personal cloud storage, or unapproved removable media [1].

**Verified citations:**
- [1] chunk 2 — `7. Passwords and Account Security`

**Assessment:** Excellent multi-section synthesis. It combines three policy areas. The single citation may be valid if the chunk contains all three sections, but the displayed heading is insufficient to establish that. Ideally, cite the individual supporting passages or section spans.

### Q23. An employee knows they will miss a project deadline because of an unexpected technical blocker. What does the Rule Book expect them to do?

**Latency:** 1388 ms  
**Cost:** $0.001210

**RAG answer:**

The Rule Book expects the employee to inform the responsible manager as soon as possible, explain the reason for the delay, and propose a revised plan when a deadline is at risk due to an unexpected technical blocker [1].

**Verified citations:**
- [1] chunk 3 — `11. Incident Reporting`

**Assessment:** Excellent. The answer accurately reflects Section 12, `Tasks, Deadlines and Quality Standards`. The displayed heading is unexpected.

### Q24. An employee wants to work remotely from a public café. What precautions should they take to protect company information?

**Latency:** 2011 ms  
**Cost:** $0.001317

**RAG answer:**

An employee working remotely from a public café should take the following precautions:

- Remain reasonably reachable during agreed working hours.
- Protect confidential information from being seen or heard by unauthorized people.
- Avoid discussing confidential matters in public places.
- Ensure that confidential information is not exposed to unauthorized individuals in the environment.
- Use approved communication channels and maintain professional conduct in remote meetings.
- Follow any separate written agreement governing flexible or remote-work arrangements if applicable.

**Verified citations:**
- [1] chunk 1 — `3. Working Hours, Attendance and Leave`
- [2] chunk 2 — `7. Passwords and Account Security`

**Assessment:** Good. The privacy and public-place precautions are grounded in the document. However, approved communication channels and remote-meeting conduct are not all specific café precautions. The answer should avoid presenting general rules as if they were café-specific security controls. The source does not explicitly prescribe VPN use, screen filters, or public Wi-Fi procedures, so the model should not invent those as company rules.

### Q25. A developer wants to merge new code containing an external library. What checks and development procedures should be followed?

**Latency:** 2527 ms  
**Cost:** $0.001316

**RAG answer:**

According to the IT Company Rule Book, before merging new code containing an external library, the developer must:

- Follow the team's approved development workflow.
- Store source code in company-approved repositories.
- Use code reviews and required testing before merging changes.
- Check the licensing, security, and project requirements of the third-party library before introducing it.
- Keep secrets out of source code by using approved secret-management systems.
- Document significant technical decisions and deployment changes.

Additionally, the developer must not deploy unreviewed or unauthorized changes to production systems [1].

**Verified citations:**
- [1] chunk 2 — `7. Passwords and Account Security`

**Assessment:** Excellent. The answer accurately combines the third-party library checks and development workflow. The source should ideally be cited to Section 9.

### Q26. An employee receives a suspicious email requesting their company login credentials. What should they do?

**Latency:** 2022 ms  
**Cost:** $0.001242

**RAG answer:**

The employee should report the suspected phishing message or unauthorized account access to the IT or security team immediately. They must never share passwords, authentication codes, recovery codes, or access tokens, and should not approve an unexpected login request. IT staff will not ask employees to disclose their passwords or one-time authentication codes [1][2].

**Verified citations:**
- [1] chunk 1 — `3. Working Hours, Attendance and Leave`
- [2] chunk 2 — `7. Passwords and Account Security`

**Assessment:** Excellent. The answer combines phishing reporting and credential-protection requirements. Section 7 is directly relevant. Verify the first citation's actual content.

### Q27. An employee is leaving the company. What responsibilities do they have regarding company property, confidential information and system access?

**Latency:** 4558 ms  
**Cost:** $0.001431

**RAG answer:**

**Company Property:** Return company equipment, access cards, documents, software licenses, and funds when requested or when employment ends; report any damaged, missing, or malfunctioning equipment; do not lend company equipment or access credentials to unauthorized people.

**Confidential Information:** Return or securely delete company information as instructed and as permitted by law; do not copy confidential information to personal email, personal cloud storage, or unapproved removable media.

**System Access:** Do not share passwords or authentication codes and maintain account security until departure; return or deactivate access credentials as part of the offboarding process [2, 15].

**Verified citations:**
- [2] chunk 2 — `7. Passwords and Account Security`
- [15] filtered out by citation verification

**Assessment:** Good, but the answer contains an unsupported extension. The Rule Book says to return company property and to return or securely delete company information as instructed. It does not explicitly define a system-access deactivation or offboarding process. Citation [15] may support the company-property part, but it was filtered out. The system should distinguish explicit policy from reasonable operational assumptions.

### Q28. A manager discovers that an employee has repeatedly falsified attendance records. Which policies may apply, and what disciplinary considerations should be taken into account?

**Latency:** 2294 ms  
**Cost:** $0.001431

**RAG answer:**

The policy on working hours, attendance, and leave states that repeated unexplained absence, time-record falsification, or misuse of leave may lead to disciplinary review. Managers should consider applicable employment laws and approved accommodations when administering attendance rules.

Regarding disciplinary action, a reported violation will be reviewed fairly, giving the employee an opportunity to provide relevant information. Outcomes may include guidance, retraining, verbal or written warnings, suspension of access, or further disciplinary action up to termination of employment. The company will consider the seriousness, frequency, impact, and context of the conduct [1][3].

**Verified citations:**
- [1] chunk 1 — `3. Working Hours, Attendance and Leave`
- [3] chunk 4 — `16. Conflicts of Interest and Outside Work`

**Assessment:** Excellent multi-hop reasoning. The first source is relevant to attendance. The disciplinary policy is Section 18, `Policy Violations and Disciplinary Action`, not Section 16. Inspect the actual chunk to determine whether the displayed heading is only the first heading in a multi-section chunk.

### Q29. An employee has a second job with a company that competes with their employer. What obligations do they have?

**Latency:** 2136 ms  
**Cost:** $0.001273

**RAG answer:**

An employee who has a second job with a company that competes with their employer must disclose this outside work because it may create an actual or perceived conflict of interest with their responsibilities. Such outside activity that may compete with the company or affect work performance requires disclosure and review under the applicable company procedure. Additionally, employees must not use company time, confidential information, equipment, or client relationships for unauthorized personal gain [1].

**Verified citations:**
- [1] chunk 4 — `16. Conflicts of Interest and Outside Work`

**Assessment:** Excellent. The answer is directly supported by Section 16.

### Q30. An employee accidentally sends confidential customer information to the wrong recipient. What should they do according to the company's policies?

**Latency:** 2144 ms  
**Cost:** $0.001238

**RAG answer:**

According to the company's policies, if an employee accidentally sends confidential customer information to the wrong recipient, they should promptly report the incident as a suspected security incident or accidental disclosure to the designated manager or security contact. They should preserve relevant evidence and must not conceal or independently investigate the incident beyond their authorization [1].

**Verified citations:**
- [1] chunk 2 — `7. Passwords and Account Security`

**Assessment:** Answer is excellent. The direct source is Section 11, `Incident Reporting`. The displayed heading is unexpected.

---

# 3. Citation problems: definitions and distinctions

These terms are related, but they should not be treated as interchangeable.

## 3.1 Citation alignment

Citation alignment asks:

**Does the citation point to the exact source passage that supports the claim?**

Example:

Question: Where should employees store work files?

Generated answer: Employees should store work files only in approved company locations.

Expected supporting source: Section 6 — Acceptable Use of Company Technology.

Displayed citation: chunk 1 — Section 3, Working Hours, Attendance and Leave.

Possible interpretations:

- The citation metadata is wrong.
- The chunk contains both Section 3 and Section 6.
- The retrieval system returned a broader chunk whose first heading is Section 3.
- The answer-generation system cited the wrong retrieved source.
- The citation renderer mapped the source ID to the wrong chunk.

**Why this matters:** Even a factually correct answer becomes difficult to audit if the user cannot find the evidence supporting it.

## 3.2 Citation accuracy

Citation accuracy asks:

**Does the cited source actually support the statement, and does it support the full extent of the statement?**

For example, Q27 says that access credentials should be returned or deactivated as part of offboarding.

The source document discusses returning company property and protecting access credentials, but it does not explicitly define a credential-deactivation procedure.

A citation to the general account-security section would not fully support the offboarding claim.

Citation accuracy therefore includes:

- Entailment: the cited text supports the claim.
- Specificity: the source supports the actual level of detail stated.
- Completeness: all material parts of the answer have evidence.
- Qualification: exceptions and limitations are preserved.
- No contradiction: the citation does not conflict with the answer.

## 3.3 Citation verification/filtering

Citation verification asks:

**Does the verification stage correctly retain supporting citations and reject unsupported ones?**

Q21 and Q27 are particularly important:

- Q21: citation [11] was filtered, although Section 11 contains incident-reporting rules relevant to the scenario.
- Q27: citation [15] was filtered, although Section 15 contains company-property rules relevant to employee departure.

This may be caused by an overly strict verifier, incorrect source mapping, insufficient verification context, or a mismatch between the citation identifier and the chunk text.

Do not assume the verifier is at fault until the exact source text and verification input are inspected.

---

# 4. Evidence of possible citation problems in Q1–Q30

The following table maps each answer to the most directly relevant section in the original Rule Book. These are expected source sections, not proof that the underlying retrieval system failed.

| Question | Expected supporting section(s) | Displayed citation concern |
|---|---|---|
| Q1 | Introduction / Purpose and Scope | No obvious issue |
| Q2 | Introduction / Purpose and Scope | No obvious issue |
| Q3 | Section 3 | Chunk 0 heading is broad |
| Q4 | Section 3 | Chunk 0 heading is broad |
| Q5 | Section 5 | Displays Section 3 |
| Q6 | Section 4 | Displays Section 3 |
| Q7 | Section 7 | One citation displays Section 3 |
| Q8 | Section 6 | Displays Section 3 |
| Q9 | Section 6 | Displays Section 3 |
| Q10 | Sections 6 and 11 | Section 7 may be indirect |
| Q11 | Section 6 | Displays Section 3 |
| Q12 | Section 9 | Displays Section 7 |
| Q13 | Section 9 | Displays Section 7 |
| Q14 | Section 10 | Displays Section 7 |
| Q15 | Section 12 | Displays Section 11 |
| Q16 | Section 13 | Displays Section 11 |
| Q17 | Sections 4 and 13 | Displays Section 3 |
| Q18 | Section 7 | Section 3 citation appears indirect |
| Q19 | Section 11 | Section 11 citation is relevant |
| Q20 | Section 9 | Displays Section 7 |
| Q21 | Sections 6, 7 and 11 | Section 11 citation filtered |
| Q22 | Sections 9, 10 and 8 | One broad citation displays Section 7 |
| Q23 | Section 12 | Displays Section 11 |
| Q24 | Sections 4, 8 and 13 | Check whether both citations support the claims |
| Q25 | Section 9 | Displays Section 7 |
| Q26 | Section 7 | Section 3 citation appears indirect |
| Q27 | Sections 8, 9 and 15 | Section 15 citation filtered; offboarding inference |
| Q28 | Sections 3 and 18 | Disciplinary citation displays Section 16 |
| Q29 | Section 16 | No obvious issue |
| Q30 | Section 11 | Displays Section 7 |

### Important observation

The displayed headings show a repeated pattern:

- Chunk 1 repeatedly displays Section 3.
- Chunk 2 repeatedly displays Section 7.
- Chunk 3 repeatedly displays Section 11.

This pattern is consistent with chunks containing multiple consecutive sections and displaying only their first heading.

For example, a chunk might contain Sections 7–10 but be labelled only with Section 7.

If that is how the index was built, many of the apparent citation mismatches may be a metadata-display issue rather than a retrieval failure.

The exact chunk text must be inspected to confirm this.

---

# 5. Probable root causes

The causes below are hypotheses to investigate, ordered roughly by how directly they fit the observed patterns. Multiple causes may coexist.

## Cause 1 — Chunk metadata stores only the first section heading

**Likelihood based on current observations: High**

### What may be happening

Suppose a chunk contains:

- Section 7 — Passwords and Account Security
- Section 8 — Confidentiality and Data Protection
- Section 9 — Software Development and Code Management
- Section 10 — Artificial Intelligence and External Tools

If the metadata stores only:

`section_title = "7. Passwords and Account Security"`

then every answer citing that chunk will display Section 7, even when the supporting paragraph is in Section 9 or Section 10.

This would explain the repeated Section 7 heading for Q12, Q13, Q14 and Q20.

### How to verify

For every cited chunk:

1. Retrieve the complete stored chunk text.
2. Print its chunk ID and document ID.
3. Print its complete metadata.
4. Search the text for the relevant section heading and supporting sentence.
5. Compare the actual supporting passage with the displayed heading.

Do not rely only on the first heading or a short chunk preview.

### Recommended fix

Store multiple section references per chunk.

Example metadata:

```json
{
  "chunk_id": "chunk_2",
  "document_id": "it_rule_book_v1",
  "section_titles": [
    "7. Passwords and Account Security",
    "8. Confidentiality and Data Protection",
    "9. Software Development and Code Management",
    "10. Artificial Intelligence and External Tools"
  ],
  "section_numbers": [7, 8, 9, 10]
}
```

For even better precision, store paragraph-level source spans:

```json
{
  "chunk_id": "chunk_2",
  "document_id": "it_rule_book_v1",
  "source_spans": [
    {
      "section_number": 7,
      "section_title": "Passwords and Account Security",
      "start_offset": 0,
      "end_offset": 850
    },
    {
      "section_number": 8,
      "section_title": "Confidentiality and Data Protection",
      "start_offset": 851,
      "end_offset": 1600
    }
  ]
}
```

The offsets above are illustrative only. Generate real offsets from the exact normalized source text.

When generating a citation, identify the supporting section or span rather than blindly displaying the chunk's first heading.

---

## Cause 2 — Chunk boundaries do not preserve section boundaries

**Likelihood: High**

### What may be happening

The chunking pipeline may split the document based only on token count or character count.

This can cause:

- Multiple sections to appear in one chunk.
- A heading to be separated from its content.
- A paragraph to be split across two chunks.
- A chunk to begin in the middle of a section.
- Metadata to describe a different section from the paragraph that supports the answer.

### Why it matters

A retrieval system can find the correct paragraph while its chunk metadata identifies the wrong section.

It can also retrieve a chunk that contains only part of a policy, forcing the generator to infer missing context.

### Recommended fix

Use structure-aware chunking:

1. Detect document headings.
2. Split the document by sections.
3. Preserve each section heading with its content.
4. Split oversized sections into smaller subchunks.
5. Attach the parent section metadata to every subchunk.
6. Preserve source offsets and page/line information where available.

Suggested hierarchy:

```text
Document
  └── Section
        └── Subsection
              └── Paragraph
                    └── Chunk
```

A chunk should always know which document, section and subsection it belongs to.

### Suggested chunk metadata

```json
{
  "document_id": "it_rule_book_v1",
  "section_number": 9,
  "section_title": "Software Development and Code Management",
  "subsection_title": null,
  "chunk_index": 2,
  "text": "All engineering personnel must follow..."
}
```

This example represents a section-preserving chunk. Adapt the schema to the actual storage system.

---

## Cause 3 — Citation IDs are being mapped to the wrong source records

**Likelihood: Medium to high**

### What may be happening

The generator may receive a list of retrieved passages with temporary identifiers:

```text
[1] Retrieved passage A
[2] Retrieved passage B
[3] Retrieved passage C
```

The answer cites `[2]`, but after reranking, filtering or deduplication, the application may reorder the passages.

If the citation ID is not preserved, `[2]` may point to a different passage when rendered.

This is a serious source-attribution defect.

### Common implementation mistakes

- Reindexing retrieved chunks after reranking.
- Reusing array positions as permanent citation IDs.
- Filtering sources but retaining old numeric references.
- Sorting chunks after generation.
- Mapping citation numbers to a different list than the one supplied to the LLM.
- Deduplicating chunks without updating citation references.
- Using a database row index instead of a stable source identifier.

### Recommended fix

Use immutable source identifiers.

Example:

```json
{
  "source_id": "src_8f3a",
  "chunk_id": "chunk_2",
  "document_id": "it_rule_book_v1",
  "text": "Employees must not submit private source code..."
}
```

The LLM should cite `source_id`, not an array position.

Maintain a mapping throughout the entire pipeline:

```text
Retrieved source
      ↓
Reranked source
      ↓
Context supplied to LLM
      ↓
Generated citation
      ↓
Verified citation
      ↓
Rendered citation
```

Every stage must preserve the same source identity.

If sources are removed, do not silently reuse their identifiers.

---

## Cause 4 — Citation verification is too strict or uses insufficient context

**Likelihood: Medium to high**

### Observed evidence

- Q21: Section 11 citation filtered.
- Q27: Section 15 citation filtered.

Both appear relevant to the scenarios.

### What may be happening

The verifier might be evaluating a citation against only the final answer sentence instead of the specific claim it supports.

Alternatively, it might be comparing the answer against an incomplete chunk or an overly short excerpt.

For example:

Claim:

"The employee must report the lost device immediately."

Evidence:

"Report lost devices, suspicious activity or suspected compromise immediately to the designated manager or security contact."

A weak verification prompt may fail if the evidence is truncated or if the verifier expects an exact wording match.

### Recommended fix

Verify each claim separately.

Example input:

```json
{
  "claim": "Employees must report lost devices immediately.",
  "evidence": "Report lost devices, suspicious activity or suspected compromise immediately to the designated manager or security contact.",
  "task": "Determine whether the evidence supports the claim."
}
```

The verifier should return a structured result:

```json
{
  "supported": true,
  "reason": "The evidence explicitly requires immediate reporting of lost devices.",
  "support_type": "explicit"
}
```

Use distinct support categories:

- `explicit`: Directly stated by the source.
- `inferred`: Reasonably derived from one or more source statements.
- `unsupported`: Not established by the source.
- `contradicted`: The source conflicts with the claim.

Do not use exact keyword matching as the sole verification method.

### Important safeguard

A more permissive verifier must not simply approve more citations.

Measure both:

- False rejection: valid supporting citations rejected.
- False acceptance: unsupported citations approved.

The goal is to minimize both.

---

## Cause 5 — The model combines several claims under one citation

**Likelihood: High for multi-hop questions**

### Observed evidence

Q22 contains several policy areas but has one citation:

- AI usage.
- Software development.
- Confidentiality and data protection.

Q25 also combines multiple development requirements under one citation.

A single broad chunk may support all claims, but this must be demonstrated by the actual text.

### Recommended fix

Use claim-level citations.

For example:

```text
The employee must not submit private source code
to public AI tools unless specifically approved [Section 10].

The developer must follow approved repository,
review and testing procedures [Section 9].

Confidential information must only be shared with
authorized recipients through approved channels [Section 8].
```

This is more auditable than attaching one citation to a long paragraph.

The system should support multiple citations for a single answer and different citations for different claims.

---

## Cause 6 — Retrieval returns a related section instead of the most direct section

**Likelihood: Medium**

### What may be happening

Hybrid retrieval may find a chunk containing related security terminology but miss the exact policy section.

For example, Q30 asks about accidentally sending customer information to the wrong recipient.

The most direct section is Section 11, Incident Reporting.

A confidentiality section may also be relevant, but the incident-reporting section is the most direct procedural source.

### Recommended fix

Use a combination of:

1. Hybrid retrieval.
2. Reranking.
3. Section-level metadata.
4. Claim-to-evidence mapping.
5. Citation validation.

Do not solve this by increasing `top_k` blindly. More retrieved chunks can introduce noise, increase latency and increase generation cost.

Instead, compare retrieval quality at several candidate depths, such as:

```text
top_k = 3
top_k = 5
top_k = 8
```

Measure whether the direct supporting passage appears in the retrieved set and whether the reranker preserves it.

Use the smallest retrieval depth that consistently provides sufficient evidence.

---

# 6. Recommended end-to-end citation architecture

The following workflow separates retrieval, answer generation, citation selection and verification.

```text
                 User Question
                       |
                       v
              Query Processing
                       |
                       v
               Hybrid Retrieval
                       |
                       v
                  Reranking
                       |
                       v
             Retrieved Source Set
                       |
                       v
             Claim-level Generation
                       |
                       v
             Claim-to-Source Mapping
                       |
                       v
             Citation Verification
                       |
              +--------+--------+
              |                 |
              v                 v
          Supported         Unsupported
              |                 |
              v                 v
       Keep Citation       Qualify, revise
                           or remove claim
              |                 |
              +--------+--------+
                       |
                       v
             Final Answer Assembly
                       |
                       v
               Citation Rendering
```

## 6.1 Retrieval stage

Every retrieved item should preserve:

- Stable source ID.
- Stable chunk ID.
- Document ID and version.
- Section number and title.
- Exact source text.
- Source offsets or paragraph identifiers.
- Retrieval score.
- Reranking score, if applicable.

Do not reconstruct citation metadata from a heading after retrieval.

## 6.2 Generation stage

Ask the model to:

- Answer only from retrieved evidence.
- Separate explicit rules from reasonable inferences.
- Attach citations to individual factual claims.
- Avoid inventing procedures or numerical details.
- State when the document does not provide the requested information.

## 6.3 Citation verification stage

For each factual claim:

1. Extract the claim.
2. Identify its cited source IDs.
3. Retrieve the exact source text.
4. Evaluate whether the source supports the claim.
5. Classify support as explicit, inferred, unsupported or contradicted.
6. Reject unsupported citations.
7. Rewrite or remove unsupported claims.
8. Preserve valid citations and stable source IDs.

## 6.4 Rendering stage

The citation renderer should display:

- Document title.
- Section title.
- Page or paragraph reference, if available.
- A source excerpt or direct source location.

For multi-section chunks, show the specific supporting section rather than the chunk's first heading.

---

# 7. Prioritized implementation plan

| Priority | Task | Expected benefit |
|---|---|---|
| P0 | Inspect actual chunk text and metadata | Determine whether the mismatch is real |
| P0 | Audit citation ID mapping through all pipeline stages | Detect wrong-source attribution |
| P0 | Investigate filtered citations [11] and [15] | Identify verifier false rejections |
| P1 | Implement section-aware chunk metadata | Improve citation traceability |
| P1 | Preserve immutable source IDs | Prevent citation mapping errors |
| P1 | Add claim-level citation mapping | Improve support precision |
| P1 | Distinguish explicit and inferred claims | Reduce unsupported policy statements |
| P2 | Evaluate reranker recall | Ensure direct evidence survives reranking |
| P2 | Improve citation verification prompts and thresholds | Reduce false rejection and false acceptance |
| P2 | Add source-span or paragraph-level citations | Make evidence easier to audit |
| P3 | Optimize retrieval depth and latency | Improve performance without sacrificing quality |

## 7.1 What not to change yet

Based on only 30 questions, there is not enough evidence to justify:

- Replacing GPT-4.1-mini.
- Replacing hybrid retrieval.
- Changing the vector database.
- Increasing `top_k` substantially.
- Disabling citation verification.
- Making the verifier more permissive without measuring false acceptance.
- Rebuilding the complete RAG architecture.

First establish where the citation defect occurs.

---

# 8. Diagnostic experiments

Run these experiments against the existing system before making architectural changes.

## Experiment 1 — Inspect the raw chunk contents

Select the following questions:

- Q5 — Dress and Client Interaction.
- Q12 — Public source-code repositories.
- Q14 — Public AI tools.
- Q15 — Deadline management.
- Q20 — Production deployment.
- Q28 — Disciplinary action.
- Q30 — Incident reporting.

For each question, record:

```text
Question ID:
Expected section:
Retrieved chunk ID:
Displayed section title:
Actual chunk contents:
Supporting paragraph found?:
Source ID:
```

**Pass condition:** The exact supporting paragraph is present in the cited chunk and the citation points to the correct document version.

## Experiment 2 — Trace citation identity

Use Q22, which combines multiple sections.

Log the source IDs at:

1. Retrieval output.
2. Reranker output.
3. LLM context.
4. LLM-generated citation list.
5. Verification input.
6. Verification output.
7. Final rendered answer.

**Pass condition:** Every citation resolves to the same original source record at every stage.

## Experiment 3 — Investigate filtered citations

Use Q21 and Q27.

For each filtered citation, log:

```text
Source ID:
Chunk ID:
Original source text:
Claim being verified:
Verifier input:
Verifier output:
Rejection reason:
```

**Pass condition:** Relevant evidence is retained, and irrelevant evidence is rejected.

## Experiment 4 — Test claim-level verification

Use Q27.

Break the answer into separate claims:

| Claim | Expected support |
|---|---|
| Return company equipment | Explicit |
| Return access cards | Explicit |
| Return or securely delete company information as instructed | Explicit |
| Do not share credentials | Explicit |
| Deactivate access credentials as part of offboarding | Unsupported by this document |

**Pass condition:** The verifier identifies the last claim as unsupported rather than approving the entire answer because most of its other claims are correct.

## Experiment 5 — Test multi-section citations

Use Q22 and Q28.

Check whether the system can cite each section separately rather than attaching a single citation to a multi-policy answer.

**Pass condition:** Every major factual claim has at least one supporting source, and no citation is attached to a claim it does not support.

---

# 9. Metrics to track in future RAG evaluations

Do not use one combined score for all citation-related behavior.

| Metric | What it measures |
|---|---|
| Retrieval Recall@K | Whether supporting evidence appears in the retrieved set |
| Reranker Recall@K | Whether supporting evidence survives reranking |
| Citation Precision | Percentage of emitted citations that genuinely support their claims |
| Citation Recall | Percentage of claims that have sufficient citations |
| Citation Entailment | Whether cited text supports the associated claim |
| Citation Mapping Accuracy | Whether the displayed citation resolves to the correct source |
| Verification False Rejection Rate | Valid citations incorrectly filtered |
| Verification False Acceptance Rate | Invalid citations incorrectly retained |
| Unsupported Claim Rate | Percentage of factual claims not supported by the source |
| Abstention Accuracy | Whether the system correctly identifies missing information |

### Suggested initial acceptance targets

These are proposed engineering targets for your evaluation, not measured results.

| Metric | Initial target |
|---|---:|
| Citation mapping accuracy | 100% |
| Citation precision | ≥ 95% |
| Citation recall | ≥ 90% |
| Retrieval Recall@5 | ≥ 90% |
| Verification false rejection rate | ≤ 5% |
| Verification false acceptance rate | ≤ 2% |
| Unsupported claim rate | ≤ 2% |

For a production policy-assistant system, citation mapping accuracy should be treated as a hard requirement: a citation must never silently point to a different source.

---

# 10. Final conclusion

The first 30 questions show that the RAG system can answer direct questions, interpret policy language, and combine information from different sections. The multi-hop answers are particularly promising.

However, the current evaluation does not yet prove that the citation system is reliable.

The repeated Section 3, Section 7 and Section 11 labels may indicate multi-section chunks with first-heading-only metadata. The filtered citations in Q21 and Q27 may indicate a separate verification issue. Unsupported details in Q27 show why claim-level verification is also necessary.

## Recommended order of work

1. Inspect the actual text of the cited chunks.
2. Verify whether each chunk contains multiple sections.
3. Trace stable source IDs from retrieval through rendering.
4. Investigate why citations [11] and [15] were filtered.
5. Introduce claim-level support classification.
6. Re-run the same 30 questions and compare results.
7. Only then consider changing chunk size, retrieval depth, reranking or model configuration.

**Bottom line:** Do not assume the retrieval engine is failing just because a displayed section heading looks wrong. First determine whether the defect is in retrieval, chunk metadata, source-ID mapping, verification, or citation rendering. Fix the actual failing stage rather than changing the entire RAG pipeline.
